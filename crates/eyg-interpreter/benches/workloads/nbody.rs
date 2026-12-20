// EYG owns both loops and threads the accumulated vector through the fold.
// Floating-point operations use host effects with little-endian binary vectors.
use super::*;
use eyg_interpreter::{Break, Value};

const N: usize = 1000;
const EPS2: f64 = 0.001;
const DT: f64 = 0.01;

fn position(i: usize) -> [f64; 3] {
    [
        (137 * i % 1009) as f64,
        (389 * i % 1013) as f64,
        (293 * i % 1019) as f64,
    ]
    .map(|x| x / 1000.0)
}

fn bytes(vector: &[f64]) -> Vec<u8> {
    vector.iter().flat_map(|x| x.to_le_bytes()).collect()
}

fn unpack<const K: usize>(value: &Value) -> [f64; K] {
    let Value::Binary(data) = value else {
        panic!("expected binary vector")
    };
    assert_eq!(data.len(), K * 8);
    std::array::from_fn(|i| f64::from_le_bytes(data[i * 8..i * 8 + 8].try_into().unwrap()))
}

fn effect<const K: usize>(label: &str, fields: [(&str, Expr); K]) -> Expr {
    let args = fields.into_iter().fold(Expr::Empty, |r, (key, value)| {
        app(app(Expr::Extend(key.into()), value), r)
    });
    app(Expr::Perform(label.into()), args)
}

fn over_bodies(initial: Expr, item: &str, acc: &str, body: Expr) -> Expr {
    app(
        binary("list_fold", var("bodies"), initial),
        lam(item, lam(acc, body)),
    )
}

fn simulation() -> Expr {
    let bodies = (0..N).rev().fold(Expr::Tail, |tail, i| {
        app(app(Expr::Cons, Expr::Binary(bytes(&position(i)))), tail)
    });
    let pair = effect(
        "Gravity",
        [
            ("target", var("target")),
            ("source", var("source")),
            ("acc", var("acc")),
        ],
    );
    let acceleration = over_bodies(Expr::Binary(vec![0; 24]), "source", "acc", pair);
    let next = effect(
        "Advance",
        [("target", var("target")), ("acc", acceleration)],
    );
    let step = over_bodies(
        Expr::Tail,
        "target",
        "output",
        app(app(Expr::Cons, next), var("output")),
    );
    app(lam("bodies", step), bodies)
}

fn execute(program: &Program) -> Value {
    let [target, source, acc] =
        ["target", "source", "acc"].map(|s| program.interner.lookup(s).unwrap());
    let mut machine = Machine::new(program);
    let mut result = machine.run();
    loop {
        let (label, args) = match result {
            Ok(output) => return output,
            Err(Break::Effect {
                label,
                lift: Value::Record(args),
            }) => (label, args),
            Err(err) => panic!("{err:?}"),
        };
        let vector = |key| unpack::<3>(args.get(key).unwrap());
        let p = vector(target);
        let mut a = vector(acc);
        let reply = match label.as_str() {
            "Gravity" => {
                let q = vector(source);
                let delta: [f64; 3] = std::array::from_fn(|k| q[k] - p[k]);
                let r2 = EPS2 + delta.iter().map(|x| x * x).sum::<f64>();
                for k in 0..3 {
                    a[k] += delta[k] / (r2 * r2.sqrt());
                }
                bytes(&a)
            }
            "Advance" => {
                let velocity = a.map(|x| x * DT);
                let mut state = [0.0; 6];
                for k in 0..3 {
                    state[k] = p[k] + velocity[k] * DT;
                    state[k + 3] = velocity[k];
                }
                bytes(&state)
            }
            _ => panic!("unexpected effect {label}"),
        };
        result = machine.resume(Value::Binary(reply.into()));
    }
}

fn check(value: &Value) {
    // Independent symmetric reference, visiting each unordered pair once.
    let mut velocities = vec![[0.0; 3]; N];
    for i in 0..N {
        for j in 0..i {
            let (p, q) = (position(i), position(j));
            let r2 = EPS2 + (0..3).map(|k| (p[k] - q[k]).powi(2)).sum::<f64>();
            let scale = DT / r2.sqrt().powi(3);
            for k in 0..3 {
                let dv = (q[k] - p[k]) * scale;
                velocities[i][k] += dv;
                velocities[j][k] -= dv;
            }
        }
    }
    let Value::List(mut output) = value.clone() else {
        panic!("expected body list")
    };
    for i in (0..N).rev() {
        let (body, tail) = output.uncons().expect("missing body");
        let state = unpack::<6>(body);
        for k in 0..3 {
            let v = velocities[i][k];
            let x = position(i)[k] + DT * v;
            for (actual, expected) in [(state[k], x), (state[k + 3], v)] {
                assert!(
                    (actual - expected).abs() < 1e-10 * (1.0 + expected.abs()),
                    "body {i} axis {k}: {actual} vs {expected}"
                );
            }
        }
        output = tail.clone();
    }
    assert!(output.is_empty());
}

pub(super) fn run(bench: &mut Bench) {
    let program = Program::lower(&simulation());
    let run = || execute(black_box(&program));
    check(&run());
    bench("nbody_1000", &|| {
        black_box(run());
    });
}
