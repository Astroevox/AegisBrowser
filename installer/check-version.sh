#!/usr/bin/env bash
# Ogni tag vX.Y.Z deve avere la stessa versione in aegis-desktop, aegis-lite e
# Cargo.lock. Il programma confronta la propria versione con il tag della
# release: una versione sbagliata blocca gli aggiornamenti.
# Uso: installer/check-version.sh            (tutti i tag e HEAD)
set -euo pipefail
fail=0
versions() {
  local rev=$1
  local desk lite lock_desk lock_lite
  desk=$(git show "$rev:crates/aegis-desktop/Cargo.toml" | sed -n 's/^version *= *"\(.*\)"/\1/p' | head -1)
  lite=$(git show "$rev:crates/aegis-lite/Cargo.toml" | sed -n 's/^version *= *"\(.*\)"/\1/p' | head -1)
  lock_desk=$(git show "$rev:Cargo.lock" | grep -A1 '^name = "aegis-desktop"$' | sed -n 's/^version = "\(.*\)"/\1/p')
  lock_lite=$(git show "$rev:Cargo.lock" | grep -A1 '^name = "aegis-lite"$' | sed -n 's/^version = "\(.*\)"/\1/p')
  echo "$desk $lite $lock_desk $lock_lite"
}
# HEAD: i quattro valori devono coincidere.
read -r d l ld ll <<<"$(versions HEAD)"
if [[ "$d" != "$l" || "$d" != "$ld" || "$d" != "$ll" ]]; then
  echo "HEAD: versioni diverse (desktop $d, lite $l, lock $ld/$ll)"
  fail=1
fi
# Tag: dalla 0.18.0, la prima con aegis-lite. Le più vecchie
# hanno già i loro pacchetti e non si possono cambiare.
for tag in $(git tag --list 'v*'); do
  want=${tag#v}
  [[ "$want" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || continue
  if [[ "$(printf "%s\n" 0.18.0 "$want" | sort -V | head -1)" != 0.18.0 ]]; then continue; fi
  read -r d l ld ll <<<"$(versions "$tag")"
  for got in "$d" "$l" "$ld" "$ll"; do
    if [[ "$got" != "$want" ]]; then
      echo "$tag: trovata la versione $got (desktop $d, lite $l, lock $ld/$ll)"
      fail=1
      break
    fi
  done
done
[[ $fail == 0 ]] && echo "Versioni e tag coerenti"
exit $fail
