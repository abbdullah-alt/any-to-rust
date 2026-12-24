use oxidize_check::check_rust;
use oxidize_codegen::generate_rust;
use oxidize_ir::SourceLang;
use oxidize_parser::parse_to_ir;

fn assert_transpiles_and_compiles(lang: SourceLang, source: &str) {
    let ir = parse_to_ir(source, &lang).expect("AST parsing should succeed");
    let rust = generate_rust(&ir);
    let check = check_rust(&rust);
    assert!(
        check.rustc_available,
        "rustc must be available to run integration tests"
    );
    assert!(
        check.success,
        "Generated Rust for {:?} failed rustc:\n--- RUST ---\n{}\n--- STDERR ---\n{}",
        lang, rust, check.raw_stderr
    );
}

#[test]
fn python_fibonacci_compiles() {
    let src = r#"
def fib(n: int) -> int:
    if n <= 1:
        return n
    return fib(n - 1) + fib(n - 2)

total = 0
for i in range(6):
    total += fib(i)
print("Total:", total)
"#;
    assert_transpiles_and_compiles(SourceLang::Python, src);
}

#[test]
fn javascript_loop_and_function_compiles() {
    let src = r#"
function add(a, b) {
    return a + b;
}

let sum = 0;
for (let i = 0; i < 5; i++) {
    sum = add(sum, i);
}
console.log("Sum:", sum);
"#;
    assert_transpiles_and_compiles(SourceLang::JavaScript, src);
}

#[test]
fn typescript_typed_function_compiles() {
    let src = r#"
function square(x: number): number {
    return x * x;
}

const value: number = square(7.0);
console.log(value);
"#;
    assert_transpiles_and_compiles(SourceLang::TypeScript, src);
}

#[test]
fn c_program_compiles() {
    let src = r#"
#include <stdio.h>

int factorial(int n) {
    int acc = 1;
    for (int i = 1; i <= n; i++) {
        acc *= i;
    }
    return acc;
}

int main() {
    int res = factorial(5);
    printf("%d\n", res);
    return 0;
}
"#;
    assert_transpiles_and_compiles(SourceLang::C, src);
}

#[test]
fn go_program_compiles() {
    let src = r#"
package main

import "fmt"

func maxVal(a int, b int) int {
    if a > b {
        return a
    }
    return b
}

func main() {
    x := maxVal(12, 42)
    fmt.Println(x)
}
"#;
    assert_transpiles_and_compiles(SourceLang::Go, src);
}

#[test]
fn java_program_compiles() {
    let src = r#"
public class Main {
    public static int doubleVal(int n) {
        return n * 2;
    }

    public static void main(String[] args) {
        int total = 0;
        for (int i = 0; i < 4; i++) {
            total += doubleVal(i);
        }
        System.out.println(total);
    }
}
"#;
    assert_transpiles_and_compiles(SourceLang::Java, src);
}
