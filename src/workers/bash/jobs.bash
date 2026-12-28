# Managed job helpers are injected only when the worker exposes its relay.
if [ -n "${DOT_CODE_BASH_JOB_ADDR-}" ] && [ -n "${DOT_CODE_BASH_JOB_CLIENT-}" ]; then
    function job { "$DOT_CODE_BASH_JOB_CLIENT" --job-client "$@"; }
fi
