package main

import (
	"errors"
	"fmt"
	"reflect"

	"github.com/itda-work/itda-markdown/diagram"
	"github.com/itda-work/itda-markdown/diagram/classdiag"
	"github.com/itda-work/itda-markdown/diagram/er"
	"github.com/itda-work/itda-markdown/diagram/flowchart"
	"github.com/itda-work/itda-markdown/diagram/gantt"
	"github.com/itda-work/itda-markdown/diagram/layered"
	"github.com/itda-work/itda-markdown/diagram/sequence"
	"github.com/itda-work/itda-markdown/diagram/state"
	"github.com/itda-work/itda-markdown/diagram/timeline"
	"github.com/itda-work/itda-markdown/mdoc"
	"github.com/itda-work/itda-markdown/mdsyntax"
	"github.com/itda-work/itda-markdown/page"
	"github.com/itda-work/itda-markdown/texmath"
)

// target 은 표본을 만드는 공개 함수 하나다. 이 목록이 기록(overlay.go)·다시 틀기(replay.go)·manifest 의 하나뿐인 원천이다.
type target struct {
	pkg, name string // 저장소 기준 패키지 폴더, 함수 이름 — 표본의 fn 은 "폴더.이름"
	fn        any
	// hook 이 있으면 name 대신 이 함수를 감싼다(공개 입구들이 모두 지나는 안쪽 함수). wrap 은 그 감싼 소스다(overlay.go).
	hook, wrap string
	// rec 은 시험 안에서 지문을 뜬 꼴(감싼 함수의 c.End)로, view 는 표본에 적을 꼴로 결과를 바꾼다. 없으면 rec 은 그대로, view 는 rec 과 같다.
	rec, view func(out []any) []any
	// tool 이면 시험에서 기록하지 않고 이 도구가 입력을 만든다(명령줄·공개 변수). sig 는 manifest 에 적을 서명이다.
	tool bool
	sig  string
	// direct 면 시험 파일이 바로 부른 것만 기록한다(rec.BeginDirect).
	direct bool
	// few 면 시험마다 fewPer 개까지만 남긴다 — 배치 시험이 글자마다 부르는 작은 함수들이라 수가 많고 서로 비슷하다.
	few bool
	// none 이면 바깥에서 부르는 시험이 없어 표본이 없다. 이 표시가 없는 함수의 표본이 없거나 있는데 표시가 남았으면 만들기·견주기가
	// 실패한다(checkFns).
	none bool
}

const fewPer = 60

// docFns 는 저장소 밖 문서의 묶음(manifest 의 docs)에 있는 함수다(docInputs).
var docFns = []string{"mdoc.Parse", "page.CheckOpts", "page.RenderViewOpts"}

// checkFns 는 묶음에 있어야 할 함수가 모두 있고 다른 함수가 없는지 본다 — 함수 하나가 통째로 사라진 것은 표본을 세어서는 모른다.
func checkFns(m manifest) error {
	want := map[string]bool{}
	if m.Docs {
		for _, fn := range docFns {
			want[fn] = true
		}
	} else {
		for _, t := range targets {
			if !t.none {
				want[t.id()] = true
			}
		}
	}
	var errs []error
	for _, f := range m.Functions {
		if !want[f.Fn] {
			errs = append(errs, fmt.Errorf("%s 의 표본이 있음 — 두 번 적혔거나, 목록(registry.go)에 없거나, 표본이 없다고 표시한 함수다", f.Fn))
		}
		delete(want, f.Fn)
	}
	for _, fn := range sortedKeys(want) {
		errs = append(errs, fmt.Errorf("%s 의 표본이 없음", fn))
	}
	return errors.Join(errs...)
}

const cliID = "cmd/itda-markdown.run"

func (t target) id() string { return t.pkg + "." + t.name }

var targets = []target{
	{pkg: "mdoc", name: "Render", fn: mdoc.Render},
	{pkg: "mdoc", name: "Parse", fn: mdoc.Parse, view: docView},
	{pkg: "mdoc", name: "ResolveFrontmatter", fn: mdoc.ResolveFrontmatter},
	{pkg: "mdoc", name: "MetaValues", fn: mdoc.MetaValues},
	{pkg: "mdoc", name: "RenderTOC", fn: mdoc.RenderTOC},
	{pkg: "mdoc", name: "ChartValues", fn: mdoc.ChartValues},
	{pkg: "mdoc", name: "ChartNumber", fn: mdoc.ChartNumber, none: true},
	{pkg: "mdoc", name: "ChartRowLimit", fn: mdoc.ChartRowLimit},
	{pkg: "mdoc", name: "ChartMaxSeries", fn: mdoc.ChartMaxSeries},
	{pkg: "mdoc", name: "ChartMaxSlices", fn: mdoc.ChartMaxSlices},
	{pkg: "mdoc", name: "ChartTypeNames", fn: mdoc.ChartTypeNames},
	{pkg: "mdoc", name: "ContainerNames", fn: mdoc.ContainerNames},
	{pkg: "mdoc", name: "CodeSrcErrorCode", fn: mdoc.CodeSrcErrorCode},
	{pkg: "mdoc", name: "CodeSrcPaths", fn: mdoc.CodeSrcPaths},
	{pkg: "mdoc", name: "CheckIncludePath", fn: mdoc.CheckIncludePath},
	{pkg: "mdoc", name: "NormalizeAliasKey", fn: mdoc.NormalizeAliasKey, none: true},
	{pkg: "mdoc", name: "NormalizeListStyle", fn: mdoc.NormalizeListStyle, none: true},
	{pkg: "mdoc", name: "SeverityOf", fn: mdoc.SeverityOf},
	{pkg: "mdoc", name: "EscapeCell", fn: mdoc.EscapeCell},
	{pkg: "mdoc", name: "FormatCell", fn: mdoc.FormatCell},
	{pkg: "mdoc", name: "FormatTable", fn: mdoc.FormatTable},
	{pkg: "mdoc", name: "TableAt", fn: mdoc.TableAt},
	{pkg: "mdoc", name: "TabBlockAt", fn: mdoc.TabBlockAt},
	{pkg: "mdoc", name: "TabPasteSpot", fn: mdoc.TabPasteSpot},
	{pkg: "mdoc", name: "TabTable", fn: mdoc.TabTable},
	{pkg: "mdoc", name: "TransposeTable", fn: mdoc.TransposeTable},
	{pkg: "mdoc", name: "WriteTable", fn: mdoc.WriteTable},
	{pkg: "mdoc", name: "InsertText", fn: mdoc.InsertText},
	{pkg: "mdoc", name: "InsertFitsAt", fn: mdoc.InsertFitsAt},
	{pkg: "mdoc", name: "InsertSpotAt", fn: mdoc.InsertSpotAt},
	{pkg: "mdoc", name: "ReplaceFitsAt", fn: mdoc.ReplaceFitsAt},
	{pkg: "mdoc", name: "NoteSlotAt", fn: mdoc.NoteSlotAt},
	{pkg: "mdoc", name: "NotesAt", fn: mdoc.NotesAt},
	{pkg: "mdoc", name: "TopBlockAt", fn: mdoc.TopBlockAt},
	{pkg: "mdoc", name: "WbFormat", fn: mdoc.WbFormat},

	{pkg: "page", name: "RenderViewOpts", fn: page.RenderViewOpts, hook: "renderViewOpts", wrap: wrapRenderViewOpts, rec: viewRec},
	{pkg: "page", name: "CheckOpts", fn: page.CheckOpts, wrap: wrapCheckOpts},
	{pkg: "page", name: "LoadThemes", fn: page.LoadThemes, wrap: wrapLoadThemes, rec: themesRec, view: themesView},
	{pkg: "page", name: "LoadThemeSet", fn: page.LoadThemeSet, wrap: wrapLoadThemeSet, rec: themesRec, view: themesView},
	{pkg: "page", name: "FolderMetaStop", fn: page.FolderMetaStop, direct: true},
	{pkg: "page", name: "ThemeFileType", fn: page.ThemeFileType, none: true},
	{pkg: "page", name: "ThemeURL", fn: page.ThemeURL, none: true},
	{pkg: "page", name: "ThemeGroups", fn: page.ThemeGroups},
	{pkg: "page", name: "ValidThemeName", fn: page.ValidThemeName},

	{pkg: "diagram/flowchart", name: "Render", fn: flowchart.Render},
	{pkg: "diagram/sequence", name: "Render", fn: sequence.Render},
	{pkg: "diagram/classdiag", name: "Render", fn: classdiag.Render},
	{pkg: "diagram/er", name: "Render", fn: er.Render},
	{pkg: "diagram/state", name: "Render", fn: state.Render},
	{pkg: "diagram/gantt", name: "Render", fn: gantt.Render},
	{pkg: "diagram/timeline", name: "Render", fn: timeline.Render},
	{pkg: "diagram/layered", name: "Layout", fn: layered.Layout},
	{pkg: "diagram/layered", name: "Basis", fn: layered.Basis, direct: true},
	{pkg: "diagram/layered", name: "ClipRect", fn: layered.ClipRect, direct: true},
	{pkg: "diagram/layered", name: "LabelSize", fn: layered.LabelSize, direct: true, few: true},
	{pkg: "diagram", name: "AccLine", fn: diagram.AccLine, few: true},
	{pkg: "diagram", name: "Caption", fn: diagram.Caption, few: true},
	{pkg: "diagram", name: "DecodeEntities", fn: diagram.DecodeEntities, few: true, none: true},
	{pkg: "diagram", name: "DecodeLabel", fn: diagram.DecodeLabel, few: true, none: true},
	{pkg: "diagram", name: "DirectiveProblem", fn: diagram.DirectiveProblem, few: true},
	{pkg: "diagram", name: "EncodeEntities", fn: diagram.EncodeEntities, few: true},
	{pkg: "diagram", name: "Kind", fn: diagram.Kind, few: true, none: true},
	{pkg: "diagram", name: "Label", fn: diagram.Label, few: true},
	{pkg: "diagram", name: "ParseFrontmatter", fn: diagram.ParseFrontmatter, few: true},
	{pkg: "diagram", name: "TextW", fn: diagram.TextW, few: true},
	{pkg: "diagram", name: "WrapLabel", fn: diagram.WrapLabel, few: true},
	{pkg: "diagram", name: "XMLProblem", fn: diagram.XMLProblem, few: true},

	{pkg: "texmath", name: "Render", fn: texmath.Render},

	{pkg: "mdsyntax", name: "Topic", fn: mdsyntax.Topic},
	{pkg: "mdsyntax", name: "Completions", fn: mdsyntax.Completions},
	{pkg: "mdsyntax", name: "Hash", fn: mdsyntax.Hash},

	// 함수가 아니라 공개 변수다 — 인자 없는 함수처럼 적는다
	{pkg: "mdoc", name: "FrontmatterSchema", fn: func() []mdoc.MetaKey { return mdoc.FrontmatterSchema }, tool: true, sig: "var FrontmatterSchema []MetaKey"},
	{pkg: "mdoc", name: "CodeSrcExts", fn: func() []string { return mdoc.CodeSrcExts }, tool: true, sig: "var CodeSrcExts []string"},

	{pkg: "cmd/itda-markdown", name: "run", fn: runCLI, tool: true,
		sig: "itda-markdown Args… (Files 를 푼 빈 폴더에서) → {Stdout, Stderr, Exit}, 실행 오류"},
}

var targetByID = func() map[string]target {
	m := map[string]target{}
	for _, t := range targets {
		m[t.id()] = t
	}
	return m
}()

// errorTypes 는 콜백이 돌려줄 수 있는 이 모듈의 오류다(rec.Decoder.Errors).
var errorTypes = map[string]reflect.Type{
	"mdoc.IncludeError": reflect.TypeFor[mdoc.IncludeError](),
}
