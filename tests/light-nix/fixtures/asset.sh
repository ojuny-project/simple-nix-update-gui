#!/bin/sh
set -eu
[ "${1:-}" = "--extract" ] || exit 1
mkdir -p dat/nix/store/aaaa-demo/bin dat/nix/store/aaaa-demo/share/doc
printf '#!/bin/sh\nexit 0\n' > dat/nix/store/aaaa-demo/bin/demo
printf 'exec /nix/store/aaaa-demo/bin/demo "$@"\n' > dat/nix/store/aaaa-demo-startup
: > dat/env
printf '#!/bin/sh\nprintf "%%s\\n" "$@" >> "${RUN_LOG:-/tmp/snu-run.log}"\n' > dat/run
printf 'probe\n' > dat/nix/store/aaaa-demo/share/doc/readme.txt
chmod +x dat/run dat/nix/store/aaaa-demo/bin/demo
