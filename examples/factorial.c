#include <stdio.h>

int factorial(int n) {
    int acc = 1;
    for (int i = 1; i <= n; i++) {
        acc *= i;
    }
    return acc;
}

int main() {
    int res = factorial(6);
    printf("%d\n", res);
    return 0;
}
