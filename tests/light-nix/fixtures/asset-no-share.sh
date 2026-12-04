#!/bin/sh
set -eu
[ "${1:-}" = "--extract" ] || exit 1
mkdir -p dat/nix/store/aaaa-demo/bin
printf '#!/bin/sh\nexit 0\n' > dat/nix/store/aaaa-demo/bin/demo
printf 'exec /nix/store/aaaa-demo/bin/demo "$@"\n' > dat/nix/store/aaaa-demo-startup
: > dat/env
printf '#!/bin/sh\nprintf "%%s\\n" "$@" >> "${RUN_LOG:-/tmp/snu-run.log}"\n' > dat/run
chmod +x dat/run dat/nix/store/aaaa-demo/bin/demo
