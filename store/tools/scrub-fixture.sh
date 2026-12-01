#!/usr/bin/env bash
# Author: David M. Anderson
# Built with AI assistance (Claude, Anthropic)

set -euo pipefail
export LC_ALL=C

if [[ $# -lt 2 || $# -gt 3 ]]; then
    echo "usage: $0 <in.eml> <out.eml> [<rules: one extended regex, a tab and its replacement per line>]" >&2
    exit 2
fi
in=$1
out=$2
rules=${3:-}

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

if [[ -n $rules ]]; then
    awk -F '\t' 'NF >= 2 && $1 !~ /^#/ { printf "s\001%s\001%s\001gI\n", $1, $2 }' "$rules" >"$work/rules.sed"
else
    : >"$work/rules.sed"
fi

tr -d '\r' <"$in" | awk -v dir="$work" '
function kept(name) {
    name = tolower(name)
    return name ~ /^(from|to|cc|reply-to|sender|subject|date|message-id|in-reply-to|references|mime-version)$/ ||
        name ~ /^(list|content)-/
}
function value(field) {
    gsub(/\n[ \t]+/, " ", field)
    sub(/^[^:]*:[ \t]*/, "", field)
    sub(/\n$/, "", field)
    return field
}
function flush(   name) {
    if (raw == "") return
    name = raw
    sub(/:.*/, "", name)
    name = tolower(name)
    if (kept(name)) {
        if (name ~ /^(message-id|in-reply-to|references)$/) gsub(/@[^>]*>/, "@example.com>", raw)
        printf "%s", raw
    }
    if (name == "content-type") type = value(raw)
    if (name == "content-transfer-encoding") encoding = value(raw)
    raw = ""
}
function boundary(field,   at, rest) {
    at = match(tolower(field), /boundary=/)
    if (!at) return ""
    rest = substr(field, at + RLENGTH)
    if (rest ~ /^"/) {
        rest = substr(rest, 2)
        sub(/".*/, "", rest)
    } else {
        sub(/[;[:space:]].*/, "", rest)
    }
    return rest
}
function body(   media, coding) {
    flush()
    print ""
    media = tolower(type)
    sub(/[;[:space:]].*/, "", media)
    if (media == "") media = "text/plain"
    coding = tolower(encoding)
    gsub(/[[:space:]]/, "", coding)
    if (coding == "") coding = "7bit"
    if (media ~ /^multipart\//) {
        bounds[++depth] = boundary(type)
        state = "between"
    } else {
        file = dir "/part" ++parts
        printf "" >file
        printf "\001%d %s %s\n", parts, coding, media
        state = "leaf"
    }
    type = encoding = ""
}
function close_leaf() {
    if (state == "leaf") close(file)
}
BEGIN { state = "header" }
state == "header" {
    if ($0 == "") { body(); next }
    if ($0 ~ /^[ \t]/ && raw != "") { raw = raw $0 "\n"; next }
    flush()
    raw = $0 "\n"
    next
}
depth > 0 && $0 == "--" bounds[depth] { close_leaf(); print; state = "header"; next }
depth > 0 && $0 == "--" bounds[depth] "--" { close_leaf(); print; depth--; state = "between"; next }
state == "leaf" { print >file; next }
{ print }
END {
    if (state == "header") body()
    close_leaf()
}' >"$work/skeleton"

hash_tokens() {
    { grep -oE '[A-Za-z0-9][A-Za-z0-9%+/-]{30,}[A-Za-z0-9]' "$1" || true; } | { grep '[0-9]' || true; } | awk '{ print length, $0 }' |
        sort -rn -u | cut -d ' ' -f 2- | while IFS= read -r token; do
        printf 's|%s|x%s|g\n' "$token" "$(printf '%s' "$token" | sha256sum | cut -c 1-16)"
    done >"$work/tokens.sed"
    sed -i -f "$work/tokens.sed" "$1"
}

scrub() {
    sed -E -i -f "$work/rules.sed" "$1"
    sed -E -i 's/([?&;](tok|eid)=)[^&"'"'"' <>]*/\1/g' "$1"
    hash_tokens "$1"
}

unfold() {
    awk 'NR > 1 && /^[ \t]/ { line = line substr($0, 2); next } NR > 1 { print line } { line = $0 } END { if (NR) print line }'
}

fold_lines() {
    awk 'BEGIN { for (i = 1; i < 256; i++) code[sprintf("%c", i)] = i }
    {
        line = $0
        width = 75
        lead = ""
        while (length(line) > width) {
            cut = width
            while (cut > 1 && code[substr(line, cut + 1, 1)] >= 128 && code[substr(line, cut + 1, 1)] < 192) cut--
            print lead substr(line, 1, cut)
            line = substr(line, cut + 1)
            lead = " "
            width = 74
        }
        print lead line
    }'
}

qp_decode() {
    awk 'BEGIN { for (i = 0; i < 256; i++) hex[sprintf("%02X", i)] = i }
    {
        line = $0
        sub(/[ \t]+$/, "", line)
        soft = line ~ /=$/
        if (soft) line = substr(line, 1, length(line) - 1)
        text = ""
        while ((at = index(line, "=")) > 0) {
            text = text substr(line, 1, at - 1)
            pair = toupper(substr(line, at + 1, 2))
            if (pair in hex) {
                text = text sprintf("%c", hex[pair])
                line = substr(line, at + 3)
            } else {
                text = text "="
                line = substr(line, at + 1)
            }
        }
        printf "%s%s", text line, soft ? "" : "\n"
    }'
}

qp_encode() {
    awk 'BEGIN { for (i = 1; i < 256; i++) code[sprintf("%c", i)] = i }
    {
        size = length($0)
        line = ""
        for (i = 1; i <= size; i++) {
            c = substr($0, i, 1)
            n = code[c]
            if ((n >= 33 && n <= 126 && c != "=") || ((c == " " || c == "\t") && i < size)) piece = c
            else piece = sprintf("=%02X", n)
            if (length(line) + length(piece) > 75) {
                print line "="
                line = ""
            }
            line = line piece
        }
        print line
    }'
}

ends_with_newline() {
    [[ -s $1 && $(tail -c 1 "$1" | od -An -tx1 | tr -d ' ') == 0a ]]
}

trailing_blank_lines() {
    tac "$1" | awk 'NF { exit } { print }'
}

part() {
    local number=$1 coding=$2 media=$3
    local source="$work/part$number" text="$work/text$number" newline=no crlf=no
    case $coding in
        base64) base64 -d -i <"$source" >"$text" ;;
        quoted-printable) qp_decode <"$source" >"$text" ;;
        *) cp "$source" "$text" ;;
    esac
    if ends_with_newline "$text"; then newline=yes; fi
    if grep -q $'\r' "$text"; then crlf=yes; fi
    tr -d '\r' <"$text" >"$text.lf"
    case $media in
        text/html)
            echo '<html><body><p>The HTML of this message is left out of the fixture.</p></body></html>' >"$text.lf"
            newline=yes
            ;;
        text/calendar | application/ics)
            unfold <"$text.lf" | sed -E -e '/^X-PM-/d' -e 's/;X-PM-[A-Z-]+=[^;:]*//g' >"$text.cal"
            scrub "$text.cal"
            cp "$text.cal" "$work/scrubbed$number"
            fold_lines <"$text.cal" >"$text.lf"
            ;;
        *)
            scrub "$text.lf"
            cp "$text.lf" "$work/scrubbed$number"
            ;;
    esac
    if [[ $crlf == yes ]]; then
        sed -i 's/$/\r/' "$text.lf"
    fi
    if [[ $newline == no ]] && ends_with_newline "$text.lf"; then
        truncate -s -1 "$text.lf"
        if [[ $crlf == yes ]]; then truncate -s -1 "$text.lf"; fi
    fi
    case $coding in
        base64)
            base64 -w 76 <"$text.lf"
            trailing_blank_lines "$source"
            ;;
        quoted-printable) qp_encode <"$text.lf" ;;
        *) cat "$text.lf" ;;
    esac
}

refuse() {
    echo "$in: $1" >&2
    exit 1
}

unscrubbable=$(awk '/^\001/ {
    split(substr($0, 2), field, " ")
    if (!(field[3] ~ /^text\// || field[3] == "application/ics") ||
        !(field[2] ~ /^(base64|quoted-printable|7bit|8bit|binary)$/))
        printf "part %s (%s, %s); ", field[1], field[3], field[2]
}' "$work/skeleton")
if [[ -n $unscrubbable ]]; then
    refuse "cannot scrub ${unscrubbable%; }: remove or replace it by hand first"
fi

scrub "$work/skeleton"

encoded=$(awk 'BEGIN { shown = "\001" } /^[A-Za-z0-9-]+:/ { name = $0; sub(/:.*/, "", name) }
    /=\?[^?]+\?[BbQq]\?[^?]*\?=/ && name != shown { shown = name; printf "%s; ", name == "" ? "a body line" : name }' "$work/skeleton")
if [[ -n $encoded ]]; then
    refuse "encoded words left in ${encoded%; }: rewrite them as plain text by hand first"
fi

while IFS= read -r line; do
    if [[ $line == $'\001'* ]]; then
        read -r number coding media <<<"${line#$'\001'}"
        part "$number" "$coding" "$media"
    else
        printf '%s\n' "$line"
    fi
done <"$work/skeleton" | sed 's/$/\r/' >"$work/out.eml"

left=$(cat "$work/skeleton" "$work"/scrubbed* 2>/dev/null |
    grep -ohE '[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,}' |
    grep -viE '@([a-z0-9-]+\.)*example\.(com|org)$' | sort -u || true)
if [[ -n $left ]]; then
    refuse "addresses left: ${left//$'\n'/ }"
fi
mv "$work/out.eml" "$out"
