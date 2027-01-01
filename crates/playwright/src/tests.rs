use std::path::Path;

use everytest_language::{Expr, ExprKind, Item, StmtKind};

use crate::{OF_PROCESS, Translation, translate};

fn typescript(source: &str) -> Translation {
    translate(source, Path::new("a.spec.ts")).unwrap()
}

fn obstacles(source: &str) -> Vec<String> {
    typescript(source).obstacles.into_iter().map(|obstacle| format!("{}: {}", obstacle.at.line, obstacle.what)).collect()
}

#[test]
fn positions_do_not_matter_and_types_are_gone() {
    let typed = typescript("const a: number = (1 as number)!;\ntype B = string;\nfunction f(x?: B): void { return g<B>(x); }");
    let plain = typescript("const a = 1; function f(x) { return g(x) }");
    assert!(typed.obstacles.is_empty());
    assert_eq!(typed.module, plain.module);
}

#[test]
fn an_import_used_as_a_type_only_is_none() {
    let translation = typescript("import { test, Page } from 'x'; import type { A } from 'y'; test('a', (page: Page) => {});");
    assert_eq!(translation.module.imports.iter().map(|import| &*import.local).collect::<Vec<_>>(), ["test"]);
}

#[test]
fn a_wait_overlaps_unless_it_is_awaited() {
    let translation = typescript("const a = page.waitForEvent('x'); await page.waitForEvent('y'); page.click();");
    let kinds: Vec<_> = translation
        .module
        .body
        .iter()
        .map(|statement| match &statement.kind {
            StmtKind::Let { value: Some(value), .. } | StmtKind::Expr(value) => &value.kind,
            other => panic!("{other:?}"),
        })
        .collect();
    assert!(matches!(kinds[..], [ExprKind::Start(_), ExprKind::Wait(_), ExprKind::Call { .. }]), "{kinds:?}");
}

#[test]
fn says_what_it_cannot_translate_and_where() {
    assert_eq!(
        obstacles("let a = 1;\nclass B { [a] = 1 }\nwith (a) {}"),
        ["2: a field with a computed name", "3: this statement"]
    );
}

#[test]
fn knows_what_a_file_needs_from_outside() {
    let translation = typescript("import x from 'y'; const a = 1; process.exit(a + x); function f() { return b; }");
    assert_eq!(translation.globals.iter().map(|(name, _)| &**name).collect::<Vec<_>>(), ["process", "b"]);
    assert_eq!(
        translation.methods.iter().map(|(name, at)| (&**name, at.column)).collect::<Vec<_>>(),
        [("process.exit", 41), ("exit", 41)]
    );
}

#[test]
fn knows_what_is_read_from_all_there_is() {
    let translation =
        typescript("globalThis.btoa('a'); global.process; globalThis.a = 1; function f(global) { return global.b; }");
    let globals: Vec<_> = translation.globals.iter().map(|(name, _)| &**name).collect();
    assert_eq!(globals, ["globalThis.btoa", "globalThis.process", "globalThis"]);
}

#[test]
fn reports_broken_files() {
    let error = translate("const a = ;", Path::new("a.ts")).unwrap_err();
    assert_eq!((error.at.line, error.at.column), (1, 11));
}

#[test]
fn functions_for_the_page_become_javascript() {
    let source = "page.evaluate((a?: number, [b]: string[] = []) => (window as any).x!.y<B>(a as unknown) satisfies C, 1);";
    let translation = typescript(source);
    assert!(translation.obstacles.is_empty(), "{:?}", translation.obstacles);
    let StmtKind::Expr(call) = &translation.module.body[0].kind else { panic!() };
    let ExprKind::Call { arguments, .. } = &call.kind else { panic!() };
    let everytest_language::Item::One(function) = &arguments[0] else { panic!() };
    let ExprKind::InPage(source) = &function.kind else { panic!() };
    assert_eq!(source.replace(' ', ""), "(a,[b]=[])=>(window).x.y(a)");
}

/// The function a page gets, one space for any number of them.
fn in_page(function: &str) -> String {
    let translation = typescript(&format!("await page.evaluate({function});"));
    assert!(translation.obstacles.is_empty(), "{:?}", translation.obstacles);
    let StmtKind::Expr(value) = &translation.module.body[0].kind else { panic!("not an expression") };
    let ExprKind::Wait(call) = &value.kind else { panic!("{value:?}") };
    let ExprKind::Call { arguments, .. } = &call.kind else { panic!("{call:?}") };
    let [Item::One(Expr { kind: ExprKind::InPage(source), .. })] = &arguments[..] else { panic!("{arguments:?}") };
    source.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[test]
fn functions_for_the_page_lose_their_types() {
    let cases = [
        ("(a: A<B>) => { type X = { y?: X }\n return (a as unknown as X)!.y! }", "(a ) => { ; return (a ) .y }"),
        ("() => { interface A { b: string } const c = <A>d; return c }", "() => { ; const c = d; return c }"),
        ("function (this: Window, a?: string) { let b!: number; return b }", "function ( a ) { let b ; return b }"),
        (
            "() => { function f(a: string): void; function f(a) {} declare const x: number; return x }",
            "() => { ; function f(a) {} ; return x }",
        ),
        (
            "() => class A<T> extends B<T> implements C, D { private readonly a?: string = 'a'; declare b: T; public static c(): void {} }",
            "() => class A extends B { a = 'a'; ; static c() {} }",
        ),
    ];
    for (given, expected) in cases {
        assert_eq!(in_page(given), expected);
    }
}

#[test]
fn an_enum_in_a_function_for_the_page_needs_more_than_that() {
    assert_eq!(obstacles("page.evaluate(() => { enum A { B } return A.B });"), ["1: TypeScript in a function for the page"]);
}

#[test]
fn elements_are_plain_data() {
    let tsx = |source: &str| translate(source, Path::new("a.spec.tsx")).unwrap();
    let element = tsx("const a = <A.b key=\"k\" c d='&lt;' {...e}>\n  one\n  two {/* no */}\n  <i>{f}</i>\n</A.b>;");
    let plain = tsx("const a = { __pw_type: 'jsx', type: A.b, props: { c: true, d: '<', ...e, children: ['one two ', \
         { __pw_type: 'jsx', type: 'i', props: { children: f }, key: undefined }] }, key: 'k' };");
    assert!(element.obstacles.is_empty());
    assert_eq!(element.module, plain.module);
}

#[test]
fn elements_become_calls_on_the_lines_they_were_on() {
    let source =
        "const a: B = (\n\t<A.b<C>\n\t\tkey=\"k\"\n\t\tc={<i />}\n\t\t{...d}\n\t>\n\t\tone\n\t\t<></>\n\t</A.b>\n);\nlast<T>(a);";
    let written = crate::for_node(source, Path::new("a.tsx")).unwrap().code;
    assert_eq!(written.lines().count(), source.lines().count());
    assert_eq!(written.lines().last(), Some("last<T>(a);"));
    let code = written.split_once("; ").unwrap().1.split_whitespace().collect::<String>();
    let expected =
        "consta:B=(_jsxs(A.b,{\"key\":\"k\",\"c\":(_jsx(\"i\",{})),...(d),children:[\"one\",_jsx(_Fragment,{}),]}));last<T>(a);";
    assert_eq!(code, expected);
}

#[test]
fn decorators_become_calls_on_the_lines_they_were_on() {
    let source =
        "@a\nexport abstract class B {\n\t@c(1)\n\tprivate get d() { return 1 }\n\t@e f?: number;\n\t@e static g = 2;\n}\n";
    let written = crate::for_node(source, Path::new("a.ts")).unwrap().code;
    assert_eq!(written.lines().count(), source.lines().count());
    let code = written.split_once("; ").unwrap().1.split_whitespace().collect::<Vec<_>>().join(" ");
    let expected = "export let B = _decorated(class B { static #_made = _decorate(this, [[\"get\", false, \"d\", [c(1),]],\
        [\"field\", false, \"f\", [e,]],[\"field\", true, \"g\", [e,]],], [a,], \"B\"); #_begun = _begin(B.#_made, this); private get d() { return 1 } \
        f?: number = _field(B.#_made, \"f\", this, undefined); static g = _field(this.#_made, \"g\", this, 2); });";
    assert_eq!(code, expected);
}

#[test]
fn imports_of_types_are_gone() {
    let source = "import a, { b, type c, d as e } from './x';\nimport { f } from './y'; // f\nimport * as g from 'z';\n\
        import './w';\nexport { h } from './v';\nlet i: f = <e.j k={a as c}></e.j>;\n@g.l class m implements b {}";
    let written = crate::for_node(source, Path::new("a.tsx")).unwrap();
    let lines: Vec<_> = written.code.lines().collect();
    assert!(lines[0].ends_with("import a, { d as e } from './x';"), "{}", lines[0]);
    assert_eq!(lines[1..5], ["; // f", "import * as g from 'z';", "import './w';", "export { h } from './v';"]);
    assert_eq!(written.imports, ["./x", "./y", "z", "./w", "./v"]);
}

#[test]
fn only_the_exit_of_the_process_can_be_listened_to_here() {
    let methods =
        typescript("process.once('exit', end); process.off('exit', end); process.on('SIGINT', end); process.once(event, end);")
            .methods;
    let of_process: Vec<_> = methods.iter().map(|(name, _)| &**name).filter(|name| name.starts_with(OF_PROCESS)).collect();
    assert_eq!(of_process, ["process.on", "process.once"]);
}
