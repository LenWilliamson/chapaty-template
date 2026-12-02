#!/usr/bin/env bash
# Copies the three built tearsheet templates into visualization/:
#   ./bin/sync-tearsheet.sh [path-to-chapaty-tearsheet]
#
# The templates are built in the chapaty-tearsheet repository with
# `npm run build`, which writes them to its dist/ folder. This script only
# copies them, so this repository never needs Node.
#
# It also writes visualization/CHAPATY_VERSION, the chapaty version in
# Cargo.lock at the time of the copy. The core library decides the shape of
# the data the page reads, so the templates belong to one core version.
# bin/pre-push.sh fails when the template moves to another version without a
# new sync.
#
# Nothing is copied unless the demo fixture of chapaty-tearsheet, which its
# pages are tested with, comes from the same chapaty version. Its
# bin/sync-fixtures.sh writes that fixture.
set -euo pipefail

RED='\033[0;31m'
GREEN='\033[0;32m'
NC='\033[0m' # No Color

cd "$(git rev-parse --show-toplevel)"

TEARSHEET="${1:-../chapaty-tearsheet}"
SOURCE="$TEARSHEET/dist"
FILES=(dashboard.html no-data.html error.html)

for file in "${FILES[@]}"; do
    if [ ! -f "$SOURCE/$file" ]; then
        echo -e "${RED}[FAIL] $SOURCE/$file not found.${NC}"
        echo "       Build the templates first: cd $TEARSHEET && npm run build"
        exit 1
    fi
done

VERSION="$(grep -A1 -x 'name = "chapaty"' Cargo.lock | grep -m1 '^version = ' | cut -d'"' -f2)"
if [ -z "$VERSION" ]; then
    echo -e "${RED}[FAIL] Could not read the chapaty version from Cargo.lock.${NC}"
    exit 1
fi

TESTED="$(cat "$TEARSHEET/test/fixtures/demo/CHAPATY_VERSION" 2>/dev/null || true)"
if [ "$TESTED" != "$VERSION" ]; then
    echo -e "${RED}[FAIL] The pages were tested with data of chapaty '${TESTED:-unknown}', but Cargo.lock uses chapaty '$VERSION'.${NC}"
    echo "       Update the data and rebuild: cd $TEARSHEET && ./bin/sync-fixtures.sh && npm run build"
    exit 1
fi

mkdir -p visualization
for file in "${FILES[@]}"; do
    cp "$SOURCE/$file" "visualization/$file"
done
echo "$VERSION" > visualization/CHAPATY_VERSION

echo -e "${GREEN}[OK] Copied ${FILES[*]} for chapaty $VERSION into visualization/.${NC}"
