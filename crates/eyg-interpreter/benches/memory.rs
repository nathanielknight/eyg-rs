#![forbid(unsafe_code)]

mod workloads;

fn main() {
    println!("workload\tallocations\ttotal_bytes\tpeak_bytes\tnet_bytes");
    workloads::for_each(|name, run| {
        let stats = allocation_counter::measure(run);
        println!(
            "{name}\t{}\t{}\t{}\t{}",
            stats.count_total, stats.bytes_total, stats.bytes_max, stats.bytes_current
        );
    });
}
