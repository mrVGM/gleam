use wasmtime::Trap;

use crate::webassembly::tests::{assert_run, call, host::Program, run_wat};

#[test]
fn prints_and_makes_tail_calls() {
    assert_run!(
        r#"
(module
  (import "gleam" "print" (func $print (param i32 i32)))
  (memory (export "memory") 1)
  (data (i32.const 0) "start\ndone\n")
  (global $steps (mut i32) (i32.const 1000000))
  (func $loop
    (if (i32.eqz (global.get $steps))
      (then
        (call $print (i32.const 6) (i32.const 5))
        (return)))
    (global.set $steps (i32.sub (global.get $steps) (i32.const 1)))
    (return_call $loop))
  (func (export "main")
    (call $print (i32.const 0) (i32.const 6))
    (call $loop)))
"#,
        "start\ndone\n"
    );
}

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

#[test]
fn stops_an_endless_loop() {
    let program = Program::new(r#"(module (func (export "main") (loop $again (br $again))))"#);
    let (mut store, instance) = program.start_with_time_limit(1);
    assert_eq!(call(&mut store, &instance, "main"), Err(Trap::Interrupt));
}
