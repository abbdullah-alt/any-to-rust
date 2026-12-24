export const SAMPLES: Record<string, string> = {
  python: `def fib(n: int) -> int:
    if n <= 1:
        return n
    return fib(n - 1) + fib(n - 2)

total = 0
for i in range(8):
    total += fib(i)
print("Fibonacci sum:", total)
`,
  javascript: `function sumRange(limit) {
    let total = 0;
    for (let i = 1; i <= limit; i++) {
        total += i;
    }
    return total;
}

const result = sumRange(10);
console.log("Sum 1..=10:", result);
`,
  typescript: `function hypotenuseSq(a: number, b: number): number {
    return a * a + b * b;
}

const value: number = hypotenuseSq(3.0, 4.0);
console.log("c^2 =", value);
`,
  c: `#include <stdio.h>

int factorial(int n) {
    int acc = 1;
    for (int i = 1; i <= n; i++) {
        acc *= i;
    }
    return acc;
}

int main() {
    int res = factorial(6);
    printf("%d\\n", res);
    return 0;
}
`,
  go: `package main

import "fmt"

func maxVal(a int, b int) int {
    if a > b {
        return a
    }
    return b
}

func main() {
    best := maxVal(19, 42)
    fmt.Println("Max:", best)
}
`,
  java: `public class Main {
    public static int doubleVal(int n) {
        return n * 2;
    }

    public static void main(String[] args) {
        int total = 0;
        for (int i = 0; i < 6; i++) {
            total += doubleVal(i);
        }
        System.out.println(total);
    }
}
`,
  ruby: `def greet(name)
  puts "Hello, #{name} from Ruby!"
end

(1..5).each do |n|
  puts n * n
end
greet("Oxidize")
`,
};
