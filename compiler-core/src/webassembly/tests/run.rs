use wasmtime::Trap;

use crate::webassembly::tests::run_wat;

#[test]
fn reports_a_trap_and_what_was_printed_before_it() {
    let run = run_wat(
        r#"
(module
  (import "gleam" "print" (func $print (param i32 i32)))
  (memory (export "memory") 1)
  (data (i32.const 0) "before\nafter\n")
  (func (export "main")
    (call $print (i32.const 0) (i32.const 7))
    (unreachable)
    (call $print (i32.const 7) (i32.const 6))))
"#,
    );
    assert_eq!(run.output, "before\n");
    assert_eq!(run.trap, Some(Trap::UnreachableCodeReached));
}
