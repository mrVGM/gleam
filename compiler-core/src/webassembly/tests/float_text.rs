// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 The Gleam contributors

//! Tests of `$rt.write_float` with many numbers. Rust also prints the shortest digits, so its
//! texts are the expected ones.

use wasmtime::{Engine, Instance, Memory, Module, Store, TypedFunc};

use crate::webassembly::link::{NO_WASI, RUNTIME};

/// Where the text is, and the end of everything that the function may write.
const TEXT: usize = 2016;
const END: usize = 2648;

struct Writer {
    store: Store<()>,
    memory: Memory,
    write_float: TypedFunc<f64, u32>,
}

impl Writer {
    fn new() -> Self {
        let code = format!("{NO_WASI}{RUNTIME}(export \"write_float\" (func $rt.write_float))");
        let engine = Engine::default();
        let module = Module::new(&engine, code).expect("the runtime is valid");
        let mut store = Store::new(&engine, ());
        let instance = Instance::new(&mut store, &module, &[]).expect("there are no imports");
        let memory = instance.get_memory(&mut store, "memory").expect("it is exported");
        let write_float =
            instance.get_typed_func(&mut store, "write_float").expect("it is exported");
        Self { store, memory, write_float }
    }

    fn text(&mut self, number: f64) -> String {
        let length = self.write_float.call(&mut self.store, number).expect("it never traps");
        let text = self.memory.data(&self.store).get(TEXT..TEXT + length as usize);
        String::from_utf8(text.expect("it is in the memory").to_vec()).expect("it is UTF-8")
    }

    /// Checks the text of the number, and of the one with the other sign.
    #[track_caller]
    fn check(&mut self, number: f64) {
        let number = number.abs();
        let expected = expected_text(number);
        assert_eq!(self.text(number), expected);
        assert_eq!(self.text(-number), format!("-{expected}"));
        assert_eq!(expected.parse(), Ok(number));
    }

    /// Also checks the next smaller and larger numbers.
    #[track_caller]
    fn check_with_neighbours(&mut self, number: f64) {
        for number in [number.next_down(), number, number.next_up()] {
            if number.is_finite() {
                self.check(number);
            }
        }
    }
}

/// The text of a number that is finite and not negative, from the digits that Rust prints.
fn expected_text(number: f64) -> String {
    let text = format!("{number:e}");
    let (digits, exponent) = text.split_once('e').expect("there is an exponent");
    let mut digits = digits.replace('.', "");
    let exponent: i32 = exponent.parse().expect("the exponent is a number");

    // If two texts are equally close, Rust takes the upper one, and JavaScript and the runtime the
    // one with an even last digit, if it is read back as the same number. The lower one may not be
    // for a power of 2, because the next smaller number is closer. This prints all digits of the
    // number, which are at most 767.
    if digits.ends_with(['1', '3', '5', '7', '9']) {
        let exact = format!("{number:.800e}").replace('.', "");
        let (start, rest) = exact.split_at(digits.len());
        let rest = rest.split('e').next().expect("there is a first part");
        let is_tie =
            rest.strip_prefix('5').is_some_and(|zeros| zeros.bytes().all(|digit| digit == b'0'));
        let lower = format!("{start}e{}", exponent + 1 - start.len() as i32);
        if is_tie && lower.parse() == Ok(number) {
            digits = start.into();
        }
    }

    match exponent {
        21.. | ..-6 => {
            let (first, others) = digits.split_at(1);
            let others = if others.is_empty() { "0" } else { others };
            format!("{first}.{others}e{exponent}")
        }
        ..0 => format!("0.{}{digits}", "0".repeat(-exponent as usize - 1)),
        0.. => {
            let point = exponent as usize + 1;
            let digits = format!("{digits:0<point$}");
            let (whole, fraction) = digits.split_at(point);
            format!("{whole}.{}", if fraction.is_empty() { "0" } else { fraction })
        }
    }
}

#[test]
fn powers_of_two() {
    let mut writer = Writer::new();
    // Multiplying is exact here, unlike `powi` for the smallest numbers.
    let mut number = f64::from_bits(1);
    while number.is_finite() {
        writer.check_with_neighbours(number);
        number *= 2.0;
    }
}

#[test]
fn powers_of_ten() {
    let mut writer = Writer::new();
    for exponent in -323..=308 {
        let number = format!("1e{exponent}").parse().expect("it is a number");
        writer.check_with_neighbours(number);
    }
}

#[test]
fn special_numbers() {
    let mut writer = Writer::new();
    for number in [0.0, f64::MIN_POSITIVE, f64::MAX, 2.0_f64.powi(53), 1e21, 0.000001] {
        writer.check_with_neighbours(number);
    }
    // Exactly between two texts, so the last digit is the even one.
    assert_eq!(writer.text(2.0_f64.powi(-25)), "2.9802322387695312e-8");
    assert_eq!(writer.text(2.0_f64.powi(-24)), "5.960464477539063e-8");
    assert_eq!(writer.text(562_949_953_421_312.25), "562949953421312.2");
    assert_eq!(writer.text(562_949_953_421_312.75), "562949953421312.8");
    for (number, text) in
        [(f64::INFINITY, "Infinity"), (-f64::INFINITY, "-Infinity"), (f64::NAN, "NaN"), (-f64::NAN, "NaN")]
    {
        assert_eq!(writer.text(number), text);
    }
}

#[test]
fn random_numbers() {
    let mut writer = Writer::new();
    // An xorshift generator, so that each run has the same numbers.
    let mut random = 0x2545_f491_4f6c_dd1d_u64;
    for _ in 0..20_000 {
        random ^= random << 13;
        random ^= random >> 7;
        random ^= random << 17;
        // All sizes of numbers.
        let number = f64::from_bits(random);
        if number.is_finite() {
            writer.check(number);
        }
        // Short texts, whole numbers, and numbers of a usual size with all digits.
        writer.check((random % 1_000_000) as f64 / 1000.0);
        writer.check((random >> (random % 64)) as f64);
        writer.check(random as f64 / 1e15);
    }
}

/// The numbers with the largest exponents need the most memory.
#[test]
fn nothing_else_is_overwritten() {
    let mut writer = Writer::new();
    let page = writer.memory.data_mut(&mut writer.store);
    page.get_mut(END..).expect("it is in the memory").fill(0xaa);
    let before = page.to_vec();
    for number in [f64::MAX, f64::from_bits(1), f64::MIN_POSITIVE, 2.2250738585072011e-308, 0.1] {
        let _ = writer.text(-number);
    }
    let page = writer.memory.data(&writer.store);
    assert_eq!(page.get(..TEXT), before.get(..TEXT));
    assert_eq!(page.get(END..), before.get(END..));
}
