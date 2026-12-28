#!/bin/sh
set -eu

binary=${1:-target/debug/hellosh}
scratch=$(mktemp -d)
trap 'rm -rf "$scratch"' EXIT HUP INT TERM

"$binary" --help | grep -q 'Hello my Shell'
"$binary" --version | grep -q '0.2.2'
"$binary" --check-config | grep -q 'config OK'
[ "$("$binary" -c 'print "hello world"')" = 'hello world' ]
[ "$(HOME="$scratch" "$binary" -c 'print ~/file')" = "$scratch/file" ]
[ "$(HOME="$scratch" "$binary" -c "print '~/file'")" = '~/file' ]

printf 'one\n' > "$scratch/one.hsh"
printf 'two\n' > "$scratch/two file.hsh"
"$binary" --complete "cat $scratch/two" | grep -Fq "$scratch/two\\ file.hsh"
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
if false {
    print wrong
}

# A comment may separate the branches.
else {
    print else-branch
}
fn identity(value) {
    return $value
}
let answer = identity("a b | cat")
print $answer
EOF

"$binary" --check "$scratch/program.hsh" | grep -q 'syntax OK'
output=$(cd "$scratch" && "$binary" program.hsh)
printf '%s\n' "$output" | grep -q '^one | cat$'
printf '%s\n' "$output" | grep -q '^handled$'
printf '%s\n' "$output" | grep -q '^5$'
printf '%s\n' "$output" | grep -q '^two file.hsh$'
printf '%s\n' "$output" | grep -q '^a b | cat$'
printf '%s\n' "$output" | grep -q '^else-branch$'

printf 'run touch should-not-exist\n' > "$scratch/not-run.hsh"
"$binary" --check "$scratch/not-run.hsh" >/dev/null
[ ! -e should-not-exist ]
printf 'if true {\n' > "$scratch/broken.hsh"
if "$binary" --check "$scratch/broken.hsh" >/dev/null 2>&1; then
    echo 'syntax check accepted a missing brace' >&2
    exit 1
fi

if "$binary" -c 'exit 7'; then
    echo 'exit status was not preserved' >&2
    exit 1
else
    [ "$?" -eq 7 ]
fi

echo 'helloShell smoke test passed'
