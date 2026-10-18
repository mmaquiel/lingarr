#!/usr/bin/env bash
set -euo pipefail

usage() {
    cat <<'EOF'
Usage: ./ci.sh [--keep-going] [--quick -p PACKAGE [-p PACKAGE ...]]

Full runs check formatting, native and WASM Clippy, native tests, unused
dependencies, dependency policy, and the release web build (when present).
--quick       Run only formatting, Clippy, and tests for the selected packages.
              lingarr-web uses WASM Clippy and has no native tests.
--keep-going  Run all applicable steps even after a failure.
-p PACKAGE    Select a package for --quick; may be repeated.
-h, --help    Show this help.

Run from the project root. Test databases must already be running; this script
never starts containers. Existing DB environment variables, even empty ones,
are preserved.
EOF
}

quick=false
keep_going=false
packages=()
native_packages=()
check_web=false
while (($#)); do
    case "$1" in
        --quick) quick=true; shift ;;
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

# Defaults match dev/db.compose.yml. Use '-' rather than ':-' to preserve
# explicitly empty values as well as nonempty overrides.
export LINGARR_TEST_POSTGRES_URL="${LINGARR_TEST_POSTGRES_URL-postgres://lingarr:lingarr@127.0.0.1:55432/lingarr}"
export LINGARR_TEST_MYSQL_URL="${LINGARR_TEST_MYSQL_URL-mysql://lingarr:lingarr@127.0.0.1:53306/lingarr}"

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
    (cd crates/web && trunk build --release)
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
else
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

summary
((failures == 0))
