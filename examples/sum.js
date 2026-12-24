function sumRange(limit) {
    let total = 0;
    for (let i = 1; i <= limit; i++) {
        total += i;
    }
    return total;
}

const result = sumRange(10);
console.log("Sum 1..=10:", result);
