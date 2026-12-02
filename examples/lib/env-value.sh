# Reads single settings of the example scripts from the environment or from the .env file at the
# repository root. Source it (it defines functions only, runs nothing):  . ../lib/env-value.sh
#
# Order: a variable that is already set (non-empty) wins; else the value of its line in the .env;
# else nothing (the caller decides: error or default). The .env also holds secrets, so it is never
# sourced, exported as a whole or printed: only the one line of the one named variable is read, as
# text (no eval, no command substitution on file content). The file is $AHORNBLATT_ENV_FILE if set,
# else .env at the repository root.
#
# Works when sourced from bash (3.2 and newer), zsh and sh/dash: no indirect expansion, no arrays,
# no bracket patterns with variables. In bash and zsh the repository root follows from the location
# of this file; in other shells it is derived from $0 (the running script, which must then be in
# examples/lib or in a directory next to it), else setting() fails with an error.

# Location of this file, evaluated once when it is sourced. eval keeps the bash and zsh syntax away
# from the shells that cannot parse it.
_gw_self=
if [ -n "${BASH_VERSION:-}" ]; then
  eval '_gw_self=${BASH_SOURCE[0]}'
elif [ -n "${ZSH_VERSION:-}" ]; then
  eval '_gw_self=${(%):-%x}'
else
  case $0 in */*) _gw_c=$(dirname -- "$0") ;; *) _gw_c=. ;; esac
  for _gw_d in "$_gw_c" "$_gw_c/../lib"; do
    if [ -f "$_gw_d/env-value.sh" ]; then _gw_self=$_gw_d/env-value.sh; break; fi
  done
fi
_gw_root=
case $_gw_self in
  '') ;;
  *) _gw_root=$(cd "$(dirname -- "$_gw_self")/../.." 2>/dev/null && pwd) || _gw_root= ;;
esac
unset _gw_self _gw_c _gw_d

# env_file_value FILE KEY: prints the value of the last "KEY=value" line of FILE ("export KEY=value"
# too; the value may be in single or double quotes, which are removed; # lines are comments).
# Exit 1 if the file is unreadable or has no such line.
env_file_value() {
  local file=$1 key=$2 line value result found=1 tab
  tab=$(printf '\t')
  [ -r "$file" ] || return 1
  while IFS= read -r line || [ -n "$line" ]; do
    line=${line%$(printf '\r')}
    while case $line in ' '*|"$tab"*) true ;; *) false ;; esac; do line=${line#?}; done
    case $line in '#'*|'') continue ;; esac
    case $line in
      export' '*|export"$tab"*)
        line=${line#export}
        while case $line in ' '*|"$tab"*) true ;; *) false ;; esac; do line=${line#?}; done
        ;;
    esac
    case $line in
      "$key"=*)
        value=${line#*=}
        case $value in
          \"*\") [ ${#value} -ge 2 ] && value=${value#\"} && value=${value%\"} ;;
          \'*\') [ ${#value} -ge 2 ] && value=${value#\'} && value=${value%\'} ;;
          *)
            while case $value in *' '|*"$tab") true ;; *) false ;; esac; do value=${value%?}; done
            ;;
        esac
        found=0
        result=$value
        ;;
    esac
  done <"$file"
  [ $found -eq 0 ] || return 1
  printf '%s\n' "$result"
}

# setting KEY: prints the value of KEY from the environment (a set shell variable counts, exported
# or not), else from the .env; exit 1 if neither has it ("not found"), exit 2 with a message on
# stderr on an error (invalid name, repository root unknown). Callers that have a default use it
# only on 1.
setting() {
  local _gw_key=$1 _gw_val _gw_file
  case $_gw_key in
    ''|[!A-Za-z_]*|*[!A-Za-z0-9_]*|_gw_*)
      echo "setting: '$_gw_key' is not a valid variable name" >&2
      return 2
      ;;
  esac
  # The name is checked above, so eval sees only letters, digits and underscores.
  eval "_gw_val=\"\${$_gw_key:-}\""
  if [ -n "$_gw_val" ]; then
    printf '%s\n' "$_gw_val"
    return 0
  fi
  if [ -n "${AHORNBLATT_ENV_FILE:-}" ]; then
    _gw_file=$AHORNBLATT_ENV_FILE
  elif [ -n "$_gw_root" ]; then
    _gw_file=$_gw_root/.env
  else
    echo "setting: cannot determine the repository root (source env-value.sh from bash or zsh, or set AHORNBLATT_ENV_FILE)" >&2
    return 2
  fi
  env_file_value "$_gw_file" "$_gw_key"
}
