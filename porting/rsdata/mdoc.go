package main

import (
	"fmt"
	"html"
	"strings"
	"unicode"
	"unicode/utf8"
)

// mdocTables 는 crates/mdoc 가 쓰는 표를 Rust 소스로 적는다 — 유니코드 범주(unicode)와, 끝에 ; 가 없어도 푸는 엔티티 이름(html).
func mdocTables() string {
	var b strings.Builder
	b.WriteString("//! Go `unicode`·`html` 의 표 — `go run ./porting/rsdata mdoc` 이 만든다. 손으로 고치지 않는다.\n")
	in := func(t *unicode.RangeTable) func(rune) bool { return func(r rune) bool { return unicode.Is(t, r) } }
	writeRanges(&b, "MARK", "범주 M.", in(unicode.M))
	writeRanges(&b, "NONSPACING", "범주 Mn.", in(unicode.Mn))
	writeRanges(&b, "SPACE_SEPARATOR", "범주 Zs.", in(unicode.Zs))
	writeRanges(&b, "UPPER", "범주 Lu.", in(unicode.Lu))
	writeRanges(&b, "HANGUL", "문자 체계 Hangul.", in(unicode.Hangul))
	names := strings.Fields(bareEntities)
	b.WriteString("\n/// 끝에 `;` 가 없어도 푸는 엔티티 이름. 이름 차례다.\n#[rustfmt::skip]\npub(crate) const BARE_ENTITY: &[&str] = &[\n")
	for i, n := range names {
		if s := html.UnescapeString("&" + n + " "); utf8.RuneCountInString(s) != 2 {
			panic("Go 가 ; 없이 풀지 않는 이름 " + n)
		}
		item(&b, i, len(names), 10, fmt.Sprintf("%q", n))
	}
	b.WriteString("];\n")
	return b.String()
}

// bareEntities 는 HTML 이 ; 없이도 받는 이름(ISO 8859-1 의 엔티티)이다. Go 의 표는 밖에 보이지 않아 여기 적고, 위에서 정말 푸는지 본다.
const bareEntities = `AElig AMP Aacute Acirc Agrave Aring Atilde Auml COPY Ccedil ETH Eacute Ecirc Egrave Euml GT Iacute Icirc Igrave Iuml LT
Ntilde Oacute Ocirc Ograve Oslash Otilde Ouml QUOT REG THORN Uacute Ucirc Ugrave Uuml Yacute aacute acirc acute aelig agrave amp aring
atilde auml brvbar ccedil cedil cent copy curren deg divide eacute ecirc egrave eth euml frac12 frac14 frac34 gt iacute icirc iexcl
igrave iquest iuml laquo lt macr micro middot nbsp not ntilde oacute ocirc ograve ordf ordm oslash otilde ouml para plusmn pound quot
raquo reg sect shy sup1 sup2 sup3 szlig thorn times uacute ucirc ugrave uml uuml yacute yen yuml`
