#!/usr/bin/env bash
# Tests of env-value.sh in every available shell (bash, zsh, dash/sh). Run:  examples/lib/env-value.test.sh
# Exits non-zero if a case fails. The part after "--inner" is plain POSIX sh so that it runs in all of them.
if [ "${1:-}" != "--inner" ]; then
  here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd) || exit 2
  status=0
  for sh in bash zsh dash sh; do
    path=$(command -v "$sh" 2>/dev/null) || { echo "SKIP $sh: not installed"; continue; }
    echo "== $sh ($path)"
    GW_LIB_DIR=$here "$path" "$here/env-value.test.sh" --inner || status=1
  done
  [ $status -eq 0 ] && echo "all shells passed" || echo "FAILED"
  exit $status
fi

fails=0
tmp=$(mktemp -d) || exit 2
trap 'rm -rf "$tmp"' EXIT
. "$GW_LIB_DIR/env-value.sh" || { echo "FAIL: cannot source env-value.sh"; exit 1; }

check() { # NAME EXPECTED ACTUAL
  if [ "$2" = "$3" ]; then echo "ok   $1"; else echo "FAIL $1: expected [$2], got [$3]"; fails=$((fails + 1)); fi
}
tab=$(printf '\t')
F=$tmp/env
export AHORNBLATT_ENV_FILE=$F

printf 'A=from-file\n' >"$F"
out=$(setting A 2>&1); check "file used" "from-file" "$out"
A=from-env; export A
out=$(setting A 2>&1); check "environment wins" "from-env" "$out"
unset A
A=unexported
out=$(setting A 2>&1); check "unexported shell variable wins" "unexported" "$out"
unset A

out=$(setting NOPE 2>&1); rc=$?; check "missing: exit 1" "1 []" "$rc [$out]"
out=$(setting 'bad key' 2>/dev/null); rc=$?; check "invalid key (space): exit 2" "2" "$rc"
out=$(setting '1X' 2>/dev/null); rc=$?; check "invalid key (digit first): exit 2" "2" "$rc"
out=$(setting 'A;touch $tmp/pwn' 2>/dev/null); rc=$?; check "invalid key (injection): exit 2" "2 absent" "$rc $([ -e "$tmp/pwn" ] && echo present || echo absent)"
out=$(setting '' 2>/dev/null); rc=$?; check "empty key: exit 2" "2" "$rc"
err=$(setting 'bad key' 2>&1 >/dev/null); case $err in ?*) m=message ;; *) m=none ;; esac; check "invalid key: message on stderr" "message" "$m"

printf 'CMD=$(touch %s/pwn1)\nTICK=`touch %s/pwn2`\nDQ="a $(touch %s/pwn3) b"\n' "$tmp" "$tmp" "$tmp" >"$F"
out=$(setting CMD); check "command substitution literal" "\$(touch $tmp/pwn1)" "$out"
out=$(setting TICK); check "backticks literal" "\`touch $tmp/pwn2\`" "$out"
out=$(setting DQ); check "double-quoted substitution literal" "a \$(touch $tmp/pwn3) b" "$out"
check "nothing executed" "absent" "$([ -e "$tmp/pwn1" ] || [ -e "$tmp/pwn2" ] || [ -e "$tmp/pwn3" ] && echo present || echo absent)"

printf 'DQ="a b"\nSQ='"'"'c d'"'"'\nexport EX=1\nexport\tTAB=2\nCR=val\r\n# C=1\n  #C=2\nC=3\nD=1\nD=2\nEQ=a=b=c\n  SP=sp  \nEMPTY=\n' >"$F"
out=$(setting DQ); check "double quotes removed" "a b" "$out"
out=$(setting SQ); check "single quotes removed" "c d" "$out"
out=$(setting EX); check "export prefix" "1" "$out"
out=$(setting TAB); check "export prefix with tab" "2" "$out"
out=$(setting CR); check "CRLF" "val" "$out"
out=$(setting C); check "comments ignored" "3" "$out"
out=$(setting D); check "duplicate keys: last wins" "2" "$out"
out=$(setting EQ); check "= in value" "a=b=c" "$out"
out=$(setting SP); check "surrounding blanks" "sp" "$out"
out=$(setting EMPTY); rc=$?; check "empty value found" "0 []" "$rc [$out]"

printf 'LEAK=secret\n' >"$F"
setting LEAK >/dev/null
env >"$tmp/childenv"
check "other variables do not reach child processes" "0" "$(grep -c -e '^LEAK=' -e '^line=' -e '^value=' -e '^result=' -e '^key=' -e '^file=' -e '^root=' "$tmp/childenv")"

# env.sh of the spire-openbao example: sourced in bash and zsh, from another directory.
ENVSH=$GW_LIB_DIR/../spire-openbao/env.sh
EMPTYF=$tmp/empty; : >"$EMPTYF"
if [ -n "${BASH_VERSION:-}" ]; then
  for sh in bash zsh; do
    p=$(command -v $sh 2>/dev/null) || { echo "SKIP env.sh in $sh: not installed"; continue; }
    run() { (cd "$tmp" && AHORNBLATT_ENV_FILE=$EMPTYF "$p" -c "$1" env-sh "$ENVSH" 2>&1); }
    out=$(run 'TRUST_DOMAIN=keep.example; . "$1"; printf %s "$TRUST_DOMAIN"'); check "env.sh in $sh: set (unexported) TRUST_DOMAIN survives" "keep.example" "$out"
    out=$(run 'export TRUST_DOMAIN=keep.example; . "$1"; printf %s "$TRUST_DOMAIN"'); check "env.sh in $sh: exported TRUST_DOMAIN survives" "keep.example" "$out"
    out=$(run 'unset TRUST_DOMAIN; . "$1"; printf %s "$TRUST_DOMAIN"'); check "env.sh in $sh: default only when unset" "agentswork.de" "$out"
    printf 'TRUST_DOMAIN=file.example\n' >"$tmp/envt"
    out=$(cd "$tmp" && AHORNBLATT_ENV_FILE=$tmp/envt "$p" -c 'unset TRUST_DOMAIN; . "$1"; printf %s "$TRUST_DOMAIN"' env-sh "$ENVSH" 2>&1); check "env.sh in $sh: value from the .env file" "file.example" "$out"
    out=$(run 'unset AHORNBLATT_IMAGE; . "$1"; printf %s "${AHORNBLATT_IMAGE-unset}"'); check "env.sh in $sh: AHORNBLATT_IMAGE unset without value" "unset" "$out"
    out=$(run 'AHORNBLATT_IMAGE=img:1; . "$1"; printf %s "${AHORNBLATT_IMAGE-unset}"'); check "env.sh in $sh: AHORNBLATT_IMAGE kept" "img:1" "$out"
  done
fi

[ $fails -eq 0 ] || { echo "$fails case(s) failed"; exit 1; }
echo "passed"
