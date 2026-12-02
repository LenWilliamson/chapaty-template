#!/usr/bin/env bash
# Copies the three built tearsheet templates and their version into
# visualization/:
#   ./bin/sync-tearsheet.sh [path-to-chapaty-tearsheet]
#
# The templates are built in the chapaty-tearsheet repository, which writes
# them to its dist/ folder. This script only copies them,
set -euo pipefail

RED='\033[0;31m'
GREEN='\033[0;32m'
NC='\033[0m' # No Color

cd "$(git rev-parse --show-toplevel)"

TEARSHEET="${1:-../chapaty-tearsheet}"
SOURCE="$TEARSHEET/dist"
FILES=(dashboard.html no-data.html error.html CHAPATY_VERSION)

for file in "${FILES[@]}"; do
    if [ ! -f "$SOURCE/$file" ]; then
        echo -e "${RED}[FAIL] $SOURCE/$file not found.${NC}"
        echo "       Build the templates first: cd $TEARSHEET && ./bin/pre-push.sh"
        exit 1
    fi
done

VERSION="$(grep -A1 -x 'name = "chapaty"' Cargo.lock | grep -m1 '^version = ' | cut -d'"' -f2)"
if [ -z "$VERSION" ]; then
    echo -e "${RED}[FAIL] Could not read the chapaty version from Cargo.lock.${NC}"
    exit 1
fi

BUILT="$(cat "$SOURCE/CHAPATY_VERSION")"
if [ "$BUILT" != "$VERSION" ]; then
    echo -e "${RED}[FAIL] The pages were built for chapaty '${BUILT:-unknown}', but Cargo.lock uses chapaty '$VERSION'.${NC}"
    echo "       Update the data and rebuild: cd $TEARSHEET && ./bin/sync-fixtures.sh && ./bin/pre-push.sh"
    exit 1
fi

mkdir -p visualization
for file in "${FILES[@]}"; do
    cp "$SOURCE/$file" "visualization/$file"
done

echo -e "${GREEN}[OK] Copied ${FILES[*]} for chapaty $VERSION into visualization/.${NC}"
