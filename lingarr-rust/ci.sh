#!/usr/bin/env bash
set -euo pipefail

usage() {
    cat <<'EOF'
Usage: ./ci.sh [--keep-going] [--quick -p PACKAGE [-p PACKAGE ...]] [--contract] [--container]

Full runs check formatting, native and WASM Clippy, native tests, unused
dependencies, dependency policy, and the release web build (when present).
--quick       Run only formatting, Clippy, and tests for the selected packages.
              lingarr-web uses WASM Clippy and has no native tests.
--contract    Run the opt-in real-server contract replay (alone, or after --quick).
--container   Run the opt-in podman build (host platform) and smoke run: wait for
              /api/health, check GET / serves the SPA with the injected base href.
              TRUNK_SHA256_AMD64 / TRUNK_SHA256_ARM64 override the pinned checksums.
--keep-going  Run all applicable steps even after a failure.
-p PACKAGE    Select a package for --quick; may be repeated.
-h, --help    Show this help.

Run from the project root. The Postgres test database must already be running;
this script never starts containers. An existing Postgres environment variable,
even an empty one, is preserved.
EOF
}

quick=false
contract=false
container=false
keep_going=false
packages=()
native_packages=()
check_web=false
while (($#)); do
    case "$1" in
        --quick) quick=true; shift ;;
        --contract) contract=true; shift ;;
        --container) container=true; shift ;;
        --keep-going) keep_going=true; shift ;;
        -p)
            if (($# < 2)) || [[ -z "$2" || "$2" == -* ]]; then
                printf 'FAIL: -p requires a package name.\n' >&2
                exit 2
            fi
            packages+=(-p "$2")
            if [[ "$2" == lingarr-web ]]; then
                check_web=true
            else
                native_packages+=(-p "$2")
            fi
            shift 2
            ;;
        -h|--help) usage; exit 0 ;;
        *) printf 'FAIL: unknown option: %s\n' "$1" >&2; usage >&2; exit 2 ;;
    esac
done

if [[ "$quick" == true && ${#packages[@]} -eq 0 ]]; then
    printf 'FAIL: --quick requires at least one -p PACKAGE.\n' >&2
    exit 2
elif [[ "$quick" == false && ${#packages[@]} -ne 0 ]]; then
    printf 'FAIL: -p is supported only with --quick.\n' >&2
    exit 2
fi

# The default matches dev/db.compose.yml. Use '-' rather than ':-' to preserve
# explicitly empty values as well as nonempty overrides.
export LINGARR_TEST_POSTGRES_URL="${LINGARR_TEST_POSTGRES_URL-postgres://lingarr:lingarr@127.0.0.1:55432/lingarr}"

results=()
failures=0
summary() {
    printf '\n=== CI summary ===\n'
    printf '%s\n' "${results[@]}"
    if ((failures)); then
        printf 'FAIL: %d step(s) failed.\n' "$failures"
    else
        printf 'PASS: all requested checks passed.\n'
    fi
}

run_step() {
    local label="$1"
    local status
    shift
    printf '\n=== %s ===\n' "$label"
    if "$@"; then
        results+=("PASS: $label")
    else
        status=$?
        results+=("FAIL: $label (exit $status)")
        failures=$((failures + 1))
        if [[ "$keep_going" == false ]]; then
            summary
            exit "$status"
        fi
    fi
}

build_web() {
    # trunk rejects NO_COLOR=1 (it expects true/false), which some agent shells set.
    (cd crates/web && env -u NO_COLOR trunk build --release)
}

container_smoke() {
    local image=localhost/lingarr:ci name=lingarr-ci-smoke port=19876 base=/lingarr
    local url="http://127.0.0.1:$port" i status=1 page
    local build_args=()
    [[ -n "${TRUNK_SHA256_AMD64-}" ]] && build_args+=(--build-arg "TRUNK_SHA256_AMD64=$TRUNK_SHA256_AMD64")
    [[ -n "${TRUNK_SHA256_ARM64-}" ]] && build_args+=(--build-arg "TRUNK_SHA256_ARM64=$TRUNK_SHA256_ARM64")
    [[ -n "${CARGO_BUILD_JOBS-}" ]] && build_args+=(--build-arg "CARGO_BUILD_JOBS=$CARGO_BUILD_JOBS")
    podman build --format docker ${build_args[@]+"${build_args[@]}"} -t "$image" . || return
    podman rm -f "$name" >/dev/null 2>&1 || true
    podman run -d --name "$name" -p "127.0.0.1:$port:9876" -e "BASE_PATH=$base" "$image" >/dev/null || return
    for ((i = 0; i < 60; i++)); do
        if curl -fsS "$url$base/api/health" >/dev/null 2>&1; then
            status=0
            break
        fi
        sleep 1
    done
    if ((status == 0)); then
        page=$(curl -fsS "$url$base/") || status=1
        if ((status == 0)) && [[ "$page" != *"<base href=\"$base/\""* ]]; then
            printf 'FAIL: GET %s/ did not contain <base href="%s/">.\n' "$base" "$base" >&2
            status=1
        fi
    else
        printf 'FAIL: %s/api/health did not answer within 60 s.\n' "$base" >&2
    fi
    ((status == 0)) || podman logs "$name" >&2 || true
    podman rm -f "$name" >/dev/null 2>&1 || true
    return "$status"
}

if [[ "$quick" == true ]]; then
    run_step 'Formatting (selected packages)' cargo fmt "${packages[@]}" --check
    if ((${#native_packages[@]})); then
        run_step 'Clippy (selected native packages)' cargo clippy "${native_packages[@]}" --all-targets -- -D warnings
    fi
    if [[ "$check_web" == true ]]; then
        run_step 'Clippy (WASM web)' cargo clippy -p lingarr-web --target wasm32-unknown-unknown -- -D warnings
    fi
    if ((${#native_packages[@]})); then
        run_step 'Tests (selected native packages)' cargo test "${native_packages[@]}"
    fi
elif [[ "$contract" == false && "$container" == false ]]; then
    run_step 'Formatting (workspace)' cargo fmt --all --check
    run_step 'Clippy (native workspace)' cargo clippy --workspace --all-targets --exclude lingarr-web -- -D warnings
    run_step 'Clippy (WASM web)' cargo clippy -p lingarr-web --target wasm32-unknown-unknown -- -D warnings
    run_step 'Tests (native workspace)' cargo test --workspace --exclude lingarr-web
    run_step 'Unused dependencies' cargo machete
    run_step 'Dependency policy' cargo deny check
    if [[ -f crates/web/index.html ]]; then
        run_step 'Web release build' build_web
    else
        printf '\n=== Web release build ===\nskipped: crates/web/index.html does not exist.\n'
        results+=('SKIP: Web release build (no crates/web/index.html)')
    fi
fi

if [[ "$contract" == true ]]; then
    run_step 'Contract replay (real Rust server)' cargo test -p lingarr-contract --test replay -- --ignored --nocapture
fi

if [[ "$container" == true ]]; then
    run_step 'Container build and smoke run (host platform)' container_smoke
fi

summary
((failures == 0))
