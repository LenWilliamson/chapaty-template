use std::{backtrace::Backtrace, panic};

use anyhow::{Context, Result};
use object_store::{ObjectStoreExt, gcp::GoogleCloudStorageBuilder, path::Path as ObjectPath};

use crate::{ACTIVE_AGENT, RESULTS_CLOUD_URI, join};

/// The name of the crash log. It lands in the agent's results folder, next to
/// the reports, so a failed run leaves its error where its results would be.
const FILE_NAME: &str = "execution_stderr.txt";

pub async fn handle_fatal_error(err: anyhow::Error) -> ! {
    let body = format!("{err:?}");
    eprintln!("{body}");
    upload_crash_log(body).await;
    std::process::exit(1);
}

pub fn install_panic_hook() {
    let default_hook = panic::take_hook();

    panic::set_hook(Box::new(move |info| {
        // Keep the default formatting/behavior (stderr message, location,
        // etc.).
        default_hook(info);
        if RESULTS_CLOUD_URI.is_some() {
            let body = format!("{info}\n\nStack Backtrace:\n{}", Backtrace::capture());

            let upload_thread = std::thread::Builder::new()
                .name("panic-crash-log-upload".to_string())
                .spawn(move || {
                    match tokio::runtime::Builder::new_current_thread()
                        .enable_all()
                        .build()
                    {
                        Ok(rt) => rt.block_on(upload_crash_log(body)),
                        Err(e) => {
                            eprintln!("Failed to start runtime for panic log upload: {e:?}");
                        }
                    }
                });

            match upload_thread {
                Ok(handle) => match handle.join() {
                    Ok(()) => {}
                    Err(e) => eprintln!("Failed to join thread for panic log upload: {e:?}"),
                },
                Err(e) => eprintln!("Failed to spawn thread for panic log upload: {e:?}"),
            }
        }

        std::process::exit(1);
    }));
}

/// Uploads the crash log next to the reports.
///
/// If `RESULTS_CLOUD_URI` is not set, nothing is uploaded. The process ends as
/// usual and the error is only printed to the console.
async fn upload_crash_log(body: String) {
    let Some(prefix) = RESULTS_CLOUD_URI.as_deref() else {
        return;
    };

    let uri = crash_log_uri(prefix);
    if let Err(upload_err) = upload_to_gcs(&uri, body).await {
        eprintln!("Failed to upload crash log to {uri}: {upload_err:?}");
    }
}

/// Uploads `data` to `uri`, a full `gs://bucket/path` location.
async fn upload_to_gcs(uri: &str, data: String) -> Result<()> {
    let rest = uri
        .strip_prefix("gs://")
        .context("the results cloud uri must start with gs://")?;
    let (bucket, path) = rest
        .split_once('/')
        .context("the results cloud uri must name a bucket and a path")?;
    let store = GoogleCloudStorageBuilder::from_env()
        .with_bucket_name(bucket)
        .build()?;

    store.put(&ObjectPath::from(path), data.into()).await?;
    Ok(())
}

/// Returns the cloud path of the crash log:
/// `{prefix}/{agent}/execution_stderr.txt`.
fn crash_log_uri(prefix: &str) -> String {
    let agent = ACTIVE_AGENT.as_ref();
    join(prefix, &format!("{agent}/{FILE_NAME}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_crash_log_lands_in_the_agent_results_folder() {
        let agent = ACTIVE_AGENT.as_ref();
        assert_eq!(
            crash_log_uri("gs://bucket/users/u/chats/c/results"),
            format!("gs://bucket/users/u/chats/c/results/{agent}/execution_stderr.txt")
        );
    }

    #[test]
    fn test_a_trailing_slash_on_the_prefix_is_ignored() {
        let agent = ACTIVE_AGENT.as_ref();
        assert_eq!(
            crash_log_uri("gs://bucket/results/"),
            format!("gs://bucket/results/{agent}/execution_stderr.txt")
        );
    }
}
