#!/usr/bin/env bash
# Build a throw-away test CA and three RFC 3161 responses for the negative tests of spec/06 test 37:
#   testca-ok.tsr          valid token from the test TSA (anchor: testca-root.pem)
#   testca-expired.tsr     TSA certificate already expired at genTime
#   testca-noncrit-chain.pem TSA certificate whose EKU timeStamping is not critical (OpenSSL refuses to
#                          sign with it, so the test checks the certificate rule directly)
# All keys are generated here and never used for anything else. Output: crates/cortex-verify/tests/fixtures/tsa/
set -euo pipefail
OUT="$(cd "$(dirname "$0")/.." && pwd)/crates/cortex-verify/tests/fixtures/tsa"
W="$(mktemp -d)"; trap 'rm -rf "$W"' EXIT
cd "$W"
cp "$OUT/fingerprint.bin" .

openssl req -x509 -newkey rsa:2048 -nodes -keyout root.key -out root.pem -subj "/CN=CORTEX Test Root" \
  -days 3650 -addext "basicConstraints=critical,CA:TRUE" -addext "keyUsage=critical,keyCertSign,cRLSign" 2>/dev/null

mk_tsa() { # name eku_critical not_before not_after
  openssl req -newkey rsa:2048 -nodes -keyout "$1.key" -out "$1.csr" -subj "/CN=CORTEX Test TSA $1" 2>/dev/null
  local crit="critical,"; [ "$2" = no ] && crit=""
  printf 'basicConstraints=CA:FALSE\nkeyUsage=critical,digitalSignature\nextendedKeyUsage=%stimeStamping\n' "$crit" > "$1.ext"
  openssl x509 -req -in "$1.csr" -CA root.pem -CAkey root.key -CAcreateserial -out "$1.pem" \
    -not_before "$3" -not_after "$4" -extfile "$1.ext" 2>/dev/null
}
mk_tsa ok yes 20250101000000Z 20350101000000Z
mk_tsa expired yes 20200101000000Z 20210101000000Z
mk_tsa noncrit no 20250101000000Z 20350101000000Z

cat > tsa.cnf <<'EOF'
[ tsa ]
default_tsa = tsa_config
[ tsa_config ]
serial = ./serial
crypto_device = builtin
signer_digest = sha256
default_policy = 1.3.6.1.4.1.99999.1
digests = sha256
accuracy = secs:1
ordering = no
tsa_name = no
ess_cert_id_chain = no
ess_cert_id_alg = sha256
EOF
echo 01 > serial
openssl ts -query -data fingerprint.bin -sha256 -cert -no_nonce -out req.tsq 2>/dev/null
cp noncrit.pem "$OUT/testca-noncrit-chain.pem"
for n in ok expired; do
  openssl ts -reply -config tsa.cnf -section tsa_config -queryfile req.tsq -signer "$n.pem" -inkey "$n.key" \
    -out "$OUT/testca-$n.tsr" 2>/dev/null
  cp "$n.pem" "$OUT/testca-$n-chain.pem"
done
cp root.pem "$OUT/testca-root.pem"
echo "test CA fixtures written to $OUT"
