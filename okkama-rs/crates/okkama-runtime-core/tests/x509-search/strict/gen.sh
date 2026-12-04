#!/bin/sh
# The strict profile's refusals name their reason (#1299). EC P-256, valid
# 100 years; the tests check at 2030-01-01.
#
#   root.der        anchor "Okkama Strict Root" (CA, keyCertSign, SKI)
#   leaf-aki.der    leaf strict.invalid from root, with authorityKeyIdentifier
#   leaf-bare.der   the same leaf without authorityKeyIdentifier, as
#                   `openssl x509 -req -extfile` makes it by default
#   inter-noku.der  CA "Okkama Strict Inter" from root, without keyUsage
#   inter-leaf.der  leaf strict.invalid from inter-noku, with authorityKeyIdentifier
set -eu
cd "$(dirname "$0")"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
key() { openssl ecparam -genkey -name prime256v1 -noout -out "$work/$1.key"; }
der() { openssl x509 -in "$work/$1.pem" -outform der -out "$1.der"; }
key root
openssl req -new -x509 -key "$work/root.key" -subj "/CN=Okkama Strict Root" -days 36500 \
  -addext "basicConstraints=critical,CA:TRUE" -addext "keyUsage=critical,keyCertSign,cRLSign" \
  -addext "subjectKeyIdentifier=hash" -out "$work/root.pem"
der root
sign() { # name subject issuer key extensions
  openssl req -new -key "$work/$4.key" -subj "$2" -out "$work/$1.csr"
  printf '%s\n' "$5" > "$work/$1.ext"
  openssl x509 -req -in "$work/$1.csr" -CA "$work/$3.pem" -CAkey "$work/$3.key" \
    -set_serial "0x$(openssl rand -hex 8)" -days 36500 -extfile "$work/$1.ext" -out "$work/$1.pem" 2>/dev/null
  der "$1"
}
key leaf; key inter-noku
leaf='subjectAltName=DNS:strict.invalid
extendedKeyUsage=serverAuth'
sign leaf-bare "/CN=strict.invalid" root leaf "$leaf"
sign leaf-aki "/CN=strict.invalid" root leaf "$leaf
authorityKeyIdentifier=keyid"
sign inter-noku "/CN=Okkama Strict Inter" root inter-noku "basicConstraints=critical,CA:TRUE
subjectKeyIdentifier=hash
authorityKeyIdentifier=keyid"
sign inter-leaf "/CN=strict.invalid" inter-noku leaf "$leaf
authorityKeyIdentifier=keyid"
