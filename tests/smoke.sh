#!/bin/sh
set -eu

binary=${1:-target/debug/hellosh}
scratch=$(mktemp -d)
trap 'rm -rf "$scratch"' EXIT HUP INT TERM

"$binary" --help | grep -q 'Hello my Shell'
"$binary" --version | grep -q '0.1.0'
"$binary" --check-config | grep -q 'config OK'
[ "$("$binary" -c 'print "hello world"')" = 'hello world' ]

printf 'one\n' > "$scratch/one.hsh"
printf 'two\n' > "$scratch/two file.hsh"
cat > "$scratch/program.hsh" <<'EOF'
let marker = 'one | cat'
print $marker
try false
if $status == 1 {
    print handled
}
capture total = printf hello | wc -c
print $total
for file in glob("*.hsh") {
    print $file
}
EOF

output=$(cd "$scratch" && "$binary" program.hsh)
printf '%s\n' "$output" | grep -q '^one | cat$'
printf '%s\n' "$output" | grep -q '^handled$'
printf '%s\n' "$output" | grep -q '^5$'
printf '%s\n' "$output" | grep -q '^two file.hsh$'

if "$binary" -c 'exit 7'; then
    echo 'exit status was not preserved' >&2
    exit 1
else
    [ "$?" -eq 7 ]
fi

echo 'helloShell smoke test passed'
