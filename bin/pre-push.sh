#!/usr/bin/env bash
# Pre-push validation. Run locally before pushing:
#   ./bin/pre-push.sh
# CI runs the same checks.
set -euo pipefail

RED='\033[0;31m'
GREEN='\033[0;32m'
YELLOW='\033[1;33m'
BLUE='\033[0;34m'
NC='\033[0m' # No Color

cd "$(git rev-parse --show-toplevel)"
echo -e "${BLUE}>>> Starting Local CI Pipeline for chapaty-template...${NC}"

# ==============================================================================
# JOB 1: Compliance & Security
# ==============================================================================

echo -e "\n${YELLOW}[1/13] Checking Security (Secrets)...${NC}"
if git ls-files --error-unmatch .env > /dev/null 2>&1; then
    echo -e "${RED}[FAIL] CRITICAL: .env file is being tracked by git! Remove it immediately.${NC}"
    exit 1
fi
echo -e "${GREEN}[OK] No leaked environment files in git index.${NC}"

echo -e "\n${YELLOW}[2/13] Checking Formatting (Nightly)...${NC}"
# rustfmt.toml relies on nightly-only options (imports_granularity, group_imports,
# wrap_comments, doc_comment_code_block_width, format_macro_bodies), so the format
# check must run on the nightly toolchain or those options are silently ignored.
if ! rustup toolchain list | grep -q nightly \
    || ! rustup component list --toolchain nightly 2>/dev/null | grep -q "rustfmt.*(installed)"; then
    echo -e "${RED}[FAIL] Nightly toolchain with rustfmt is required to enforce rustfmt.toml.${NC}"
    echo "       Please run: rustup toolchain install nightly && rustup component add rustfmt --toolchain nightly"
    exit 1
fi
cargo +nightly fmt --all -- --check || { echo -e "${RED}[FAIL] Formatting invalid. Run 'cargo +nightly fmt --all' to fix.${NC}"; exit 1; }
echo -e "${GREEN}[OK] Formatting is correct.${NC}"

echo -e "\n${YELLOW}[3/13] Checking Cargo.toml Sort Order...${NC}"
if ! command -v cargo-sort &> /dev/null; then
    echo -e "${RED}[FAIL] 'cargo-sort' is not installed.${NC}"
    echo "       Please run: cargo install cargo-sort"
    exit 1
fi
cargo sort --check || { echo -e "${RED}[FAIL] Cargo.toml is unsorted. Run 'cargo sort' to fix.${NC}"; exit 1; }
echo -e "${GREEN}[OK] Cargo.toml dependencies are sorted.${NC}"

echo -e "\n${YELLOW}[4/13] Checking chapaty Dependency (No Local Path)...${NC}"
# Template users must depend on the published crates.io release, not a local
# checkout of the chapaty core lib, or CI/other machines will fail to build.
if grep -E '^chapaty\s*=.*path\s*=' Cargo.toml > /dev/null 2>&1; then
    echo -e "${RED}[FAIL] Cargo.toml contains a local path dependency for chapaty:${NC}"
    grep -E '^chapaty\s*=.*path\s*=' Cargo.toml
    echo "       Replace it with the latest version from crates.io, e.g.:"
    echo "         chapaty = \"<latest-version>\""
    echo "       Check the current release at: https://crates.io/crates/chapaty"
    exit 1
fi
echo -e "${GREEN}[OK] chapaty is pinned to a published release.${NC}"

echo -e "\n${YELLOW}[5/13] Checking Tearsheet Pages Match chapaty...${NC}"
# The core library decides the shape of the data the tearsheet page reads, so
# the pages in visualization/ belong to one chapaty version. bin/sync-tearsheet.sh
# records it in visualization/CHAPATY_VERSION when it copies the pages.
WANT="$(grep -A1 -x 'name = "chapaty"' Cargo.lock | grep -m1 '^version = ' | cut -d'"' -f2)"
HAVE="$(cat visualization/CHAPATY_VERSION 2>/dev/null || true)"
if [ "$WANT" != "$HAVE" ]; then
    echo -e "${RED}[FAIL] The tearsheet pages are for chapaty '${HAVE:-unknown}', but Cargo.lock uses chapaty '$WANT'.${NC}"
    echo "       Rebuild them in chapaty-tearsheet (npm run build), then run: ./bin/sync-tearsheet.sh"
    exit 1
fi
echo -e "${GREEN}[OK] Tearsheet pages are for chapaty $WANT.${NC}"

# ==============================================================================
# JOB 2: Build, Test & Verify
# ==============================================================================

echo -e "\n${YELLOW}[6/13] Security Audit (Dependencies)...${NC}"
if ! command -v cargo-audit &> /dev/null; then
    echo -e "${RED}[FAIL] 'cargo-audit' is not installed.${NC}"
    echo "       Please run: cargo install cargo-audit"
    exit 1
fi
cargo audit
echo -e "${GREEN}[OK] Dependencies audited.${NC}"

echo -e "\n${YELLOW}[7/13] Linting (Clippy)...${NC}"
cargo clippy --all-targets --all-features -- -D warnings
echo -e "${GREEN}[OK] Code is clean.${NC}"

echo -e "\n${YELLOW}[8/13] Building Workspace...${NC}"
cargo build --all-features
echo -e "${GREEN}[OK] Workspace compiled successfully.${NC}"

echo -e "\n${YELLOW}[9/13] Running Unit & Integration Tests...${NC}"
cargo test --all-features --tests
echo -e "${GREEN}[OK] All tests passed.${NC}"

echo -e "\n${YELLOW}[10/13] Verifying Documentation Layout...${NC}"
# Catches broken intra-doc links etc. This is a binary-only crate (no
# src/lib.rs), so there are no doctests to run here -- 'cargo test --doc'
# would error with "no library targets found".
export RUSTDOCFLAGS="-D warnings"
cargo doc --no-deps --document-private-items --all-features
echo -e "${GREEN}[OK] Documentation builds successfully.${NC}"

echo -e "\n${YELLOW}[11/13] Building Release Binary...${NC}"
cargo build --release
echo -e "${GREEN}[OK] Release binary compiled successfully.${NC}"

echo -e "\n${YELLOW}[12/13] Running Demo via 'make run' (Sanity Check)...${NC}"
# End-to-end sanity check: runs the active agent's backtest and writes the
# tearsheet, exactly like a real user's first 'make run'. The demo agent trades,
# so the page must be the dashboard and not the error page.
rm -f chapaty/reports/demo/tearsheet.html
make run
if ! grep -q 'id="chapaty-data"' chapaty/reports/demo/tearsheet.html 2>/dev/null; then
    echo -e "${RED}[FAIL] make run did not write the dashboard to chapaty/reports/demo/tearsheet.html.${NC}"
    exit 1
fi
echo -e "${GREEN}[OK] Demo agent ran end-to-end and wrote its tearsheet.${NC}"

# ==============================================================================
# JOB 3: Container Images
# ==============================================================================

echo -e "\n${YELLOW}[13/13] Building Container Images (Sanity Check)...${NC}"
# Both images are built here so that a broken Dockerfile is caught now,
# rather than at release time. Nothing is pushed.
# 
# Publishing happens only from a release tag, in the Images workflow.
#
# The build runs for this machine's own processor. It is sufficent to prove
# the file paths, the layer order and every command in the Dockerfile are
# correct. CI then does the same.
if ! docker info > /dev/null 2>&1; then
    echo -e "${RED}[FAIL] Docker is not running, so the images cannot be built.${NC}"
    echo "       Start Docker and run this again."
    echo ""
    echo "       If you are using this repository as a template you do not need"
    echo "       any of this. Delete bin/build-images.sh, deploy/, .dockerignore,"
    echo "       .github/workflows/base-image.yaml and this step. See the README."
    exit 1
fi

# The order matters. The agent image starts from the base image and compiles
# with the network switched off, so the base has to exist first. Passing 'all'
# builds them in that order.
./bin/build-images.sh all
echo -e "${GREEN}[OK] All container images built. Nothing was pushed.${NC}"

echo -e "\n${GREEN}>>> SUCCESS! All checks passed. Ready to push.${NC}"
