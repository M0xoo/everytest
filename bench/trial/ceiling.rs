//! How much faster this machine does the same work on more threads, when nothing is shared: no tool can gain more.
use std::hint::black_box;
use std::time::Instant;

fn main() {
    let work = |parts: u64| {
        let mut sum = 1u64;
        for i in 0..black_box(parts * 40_000_000) {
            sum = black_box(sum.wrapping_mul(6364136223846793005).wrapping_add(i));
        }
        sum
    };
    let mut times: Vec<Vec<f64>> = vec![Vec::new(); 3];
    for _ in 0..9 {
        for (at, threads) in [1u64, 2, 4].into_iter().enumerate() {
            let began = Instant::now();
            std::thread::scope(|scope| (0..threads).for_each(|_| drop(scope.spawn(|| black_box(work(4 / threads))))));
            times[at].push(began.elapsed().as_secs_f64() * 1000.0);
        }
    }
    let middle: Vec<f64> = times.iter_mut().map(|all| { all.sort_by(f64::total_cmp); all[all.len() / 2] }).collect();
    println!("\nThe machine itself, the same work on 1, 2 and 4 threads: {:.0}, {:.0} and {:.0} ms, so at most {:.2}x and {:.2}x\n", middle[0], middle[1], middle[2], middle[0] / middle[1], middle[0] / middle[2]);
}
