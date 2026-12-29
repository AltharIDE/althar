# althar-device

Gives each task a phone of its own: a simulator that is started, given the task's app, read, pressed and let go of. The runtime runs one `althar-device` on a Mac and asks it over its pipes. It is in Rust, and does iPhone simulators; nothing in Althar runs it yet.

Apple's `simctl` makes, starts and deletes the simulators. [baguette](https://github.com/tddworks/baguette), a program apart, reads their screens and presses for a person, so the private frameworks of Apple's it needs stay out of this one. Both must be there: Xcode with an iOS runtime, and `brew install baguette`.

## Run it

```sh
cargo run -p althar-device -- --set /tmp/simulators --cap 2
```

`--set` is the folder its simulators live in, a set of Althar's own, so none of the person's is ever listed, stopped or deleted. One `althar-device` has a folder at a time. `--cap` is how many run at once: each takes about 4 GB.

A line of JSON asks, and a line answers with the same `id`. Different tasks' requests are done side by side, so answers come as they are ready; one task's are done in turn.

```json
{"id":1,"call":"start","task":"t1"}
{"id":2,"call":"install","task":"t1","app":"/path/to/My.app"}
{"id":3,"call":"open","task":"t1","app":"com.example.app"}
{"id":4,"call":"act","task":"t1","act":{"do":"tap","name":"Sign In"}}
{"id":5,"call":"stop","task":"t1"}
```

Every call and act is in [wire.rs](src/wire.rs), and every refusal's code. An act that found nothing to press is an answer, not a refusal: it says what the screen has instead. An act is never made twice, as the app may have acted on the first.

When its input ends, it shuts down what it started and keeps each simulator for its task's next start. One killed outright can't, so the next shuts down what it left.

## Test it

```sh
cargo clippy --locked -p althar-device --all-targets -- -D warnings
cargo test --locked -p althar-device
```

The tests need no Mac: they run the built binary with scripts in the place of `xcrun` and `baguette`. `trial/` holds the measurements the design rests on, and `trial/device.ts`, which drives the binary against a real simulator.
