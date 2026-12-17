// The Go twins of loops.ok (#1524).
package main

import (
	"fmt"
	"os"
	"time"
)

type Pointers struct{ left, right int }

func (p Pointers) advanced() Pointers  { return Pointers{p.left + 1, p.right} }
func (p Pointers) retreated() Pointers { return Pointers{p.left, p.right - 1} }
func (p Pointers) crossed() bool       { return p.left >= p.right }

type Shape interface{ area(k int) int }
type Square struct{ side int }
type Rect struct{ a, b int }

func (s *Square) area(k int) int { return s.side*s.side + k }
func (s *Rect) area(k int) int   { return s.a*s.b + k }

//go:noinline
func loopSum(n int) int {
	acc := 0
	for i := 0; i < n; i++ {
		acc += i
	}
	return acc
}

//go:noinline
func bareLoop(n int) int {
	acc, at := 0, 0
	for {
		if at >= n {
			return acc
		}
		acc += at
		at++
	}
}

//go:noinline
func forArray(a []int, rounds int) int {
	acc := 0
	for r := 0; r < rounds; r++ {
		for _, x := range a {
			acc += x
		}
	}
	return acc
}

// idiomatic: the result's room is known for map, not for filter
//
//go:noinline
func mapped(a []int, rounds int) int {
	acc := 0
	for r := 0; r < rounds; r++ {
		b := make([]int, len(a))
		for i, x := range a {
			b[i] = x + r
		}
		acc += b[r]
	}
	return acc
}

//go:noinline
func filtered(a []int, rounds int) int {
	acc := 0
	for r := 0; r < rounds; r++ {
		var b []int
		for _, x := range a {
			if x%3 == 0 {
				b = append(b, x)
			}
		}
		acc += len(b)
	}
	return acc
}

//go:noinline
func chained(a []int, rounds int) int {
	acc := 0
	for r := 0; r < rounds; r++ {
		b := make([]int, len(a))
		for i, x := range a {
			b[i] = x + r
		}
		var c []int
		for _, x := range b {
			if x%3 == 0 {
				c = append(c, x)
			}
		}
		for _, x := range c {
			acc += x
		}
	}
	return acc
}

//go:noinline
func branches(n int) int {
	acc := 0
	for i := 0; i < n; i++ {
		if i%3 == 0 {
			acc += 1
		} else if i%5 == 0 {
			acc += 2
		} else if i > 1000 {
			acc += 3
		} else {
			acc += 4
		}
	}
	return acc
}
func fib(n int) int {
	if n < 2 {
		return n
	}
	return fib(n-1) + fib(n-2)
}

//go:noinline
func arraySum(a []int, rounds int) int {
	acc := 0
	for r := 0; r < rounds; r++ {
		for i := 0; i < len(a); i++ {
			acc += a[i]
		}
	}
	return acc
}

//go:noinline
func search(a []int, target int) int {
	p := Pointers{0, len(a) - 1}
	for !p.crossed() {
		t := a[p.left] + a[p.right]
		if t == target {
			return p.left
		} else if t < target {
			p = p.advanced()
		} else {
			p = p.retreated()
		}
	}
	return -1
}
func searches(a []int, rounds int) int {
	acc := 0
	for r := 0; r < rounds; r++ {
		acc += search(a, len(a)+1+r*2)
	}
	return acc
}

//go:noinline
func shapes(s []Shape, n int) int {
	acc := 0
	for i := 0; i < n; i++ {
		acc += s[i%4].area(i)
	}
	return acc
}

//go:noinline
func alloc(n int) int {
	v := []*Pointers{}
	for i := 0; i < n; i++ {
		v = append(v, &Pointers{i, i + 1})
	}
	acc := 0
	for _, p := range v {
		acc += p.right
	}
	return acc
}

//go:noinline
func plain(n int) int {
	acc := 0
	for i := 0; i < n; i++ {
		acc += 3
	}
	return acc
}

//go:noinline
func branch(n int) int {
	acc := 0
	for i := 0; i < n; i++ {
		if acc > i+i {
			acc += 1
		} else {
			acc += 3
		}
	}
	return acc
}

//go:noinline
func rem(n int) int {
	acc := 0
	for i := 0; i < n; i++ {
		acc += i % 3
	}
	return acc
}

//go:noinline
func divisible(n int) int {
	acc := 0
	for i := 0; i < n; i++ {
		if i%3 == 0 {
			acc += 1
		} else {
			acc += 2
		}
	}
	return acc
}
func main() {
	a := make([]int, 100000)
	for i := range a {
		a[i] = i * 2
	}
	s := []Shape{&Square{3}, &Rect{2, 5}, &Square{4}, &Rect{1, 7}}
	for _, name := range os.Args[1:] {
		for r := 0; r < 5; r++ {
			t := time.Now()
			v := 0
			switch name {
			case "for-range":
				v = loopSum(20000000)
			case "loop":
				v = bareLoop(20000000)
			case "for-array", "reduce":
				v = forArray(a, 100)
			case "map":
				v = mapped(a, 100)
			case "filter":
				v = filtered(a, 100)
			case "chain":
				v = chained(a, 100)
			case "branches":
				v = branches(10000000)
			case "fib":
				v = fib(32)
			case "array-index":
				v = arraySum(a, 100)
			case "search":
				v = searches(a, 100)
			case "plain":
				v = plain(20000000)
			case "branch":
				v = branch(20000000)
			case "rem":
				v = rem(20000000)
			case "divisible":
				v = divisible(20000000)
			case "role":
				v = shapes(s, 10000000)
			case "alloc":
				v = alloc(1000000)
			default:
				panic("unknown kernel " + name)
			}
			fmt.Println(name, time.Since(t).Nanoseconds(), v)
		}
	}
}
