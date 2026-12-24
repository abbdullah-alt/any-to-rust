def fib(n: int) -> int:
    if n <= 1:
        return n
    return fib(n - 1) + fib(n - 2)

total = 0
for i in range(8):
    total += fib(i)
print("Fibonacci sum:", total)
