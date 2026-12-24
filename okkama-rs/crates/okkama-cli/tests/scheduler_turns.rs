//! #1667: a scheduler with ready frames still gives sockets, processes and timers their turn.
mod tree;

/// Two tasks keep each other ready through channels until `stopped` is set, or for at most ten seconds.
const BUSY: &str = r#"
import "io/stdout" take Stdout;
import "async/channel" take Channel, Sending, Receiving;
import "async/event" take Event;
import "time/clock" take SystemClock;
import "time/duration" take Duration;

object Player {
    has input is Receiving<bool>;
    has output is Sending<bool>;
    has stopped is Event;
    Player(:input, :output, :stopped);
    async play() is bool {
        let clock = SystemClock();
        let before = clock.monotonic_instant();
        loop {
            let on = await input.item();
            await output.send(on && !stopped.ready() && (clock.monotonic_instant() - before)::Span::seconds < 10.rat());
            if !on { return stopped.ready(); }
        }
    }
}

object Table {
    has stopped is Event;
    Table(:stopped);
    async busy() is string {
        let left is Channel<bool> = Channel(capacity: 2);
        let right is Channel<bool> = Channel(capacity: 2);
        let other = spawn Player(input: left.receiving(), output: right.sending(), stopped: stopped).play();
        await left.sending().send(true);
        let served = await Player(input: right.receiving(), output: left.sending(), stopped: stopped).play();
        if served { "served"; } else { "starved"; }
    }
}
"#;

fn outcome(name: &str, imports: &str, rest: &str) -> String {
    let path = std::env::temp_dir().join(format!("okkama-1667-{}-{name}.ok", std::process::id()));
    std::fs::write(&path, format!("module {name};\n{imports}{BUSY}{rest}")).unwrap();
    let output = tree::okkama().arg("run").arg(&path).output().unwrap();
    let _ = std::fs::remove_file(&path);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    String::from_utf8(output.stdout).unwrap()
}

#[test]
fn a_timer_rings_while_other_tasks_stay_ready() {
    let printed = outcome("timer", "", r#"
object Alarm {
    has stopped is Event;
    Alarm(:stopped);
    async ring() is void { await SystemClock().wait(Duration(seconds: rat(20, 1000))); stopped.set(); }
}
async main() is int {
    let stopped = Event();
    let alarm = spawn Alarm(stopped: stopped).ring();
    Stdout().writeln(await Table(stopped: stopped).busy());
    await alarm;
    0;
}
"#);
    assert_eq!(printed, "served\n");
}

/// The end of a child process reaches the scheduler through the reactor, as a socket's readiness does.
#[cfg(unix)]
#[test]
fn a_process_ends_while_other_tasks_stay_ready() {
    let printed = outcome("process", "import \"os/process\" take Process;\nimport \"os/command\" take InheritedCommand;\nimport \"fs/path\" take Path;\n", r#"
object Child {
    has stopped is Event;
    Child(:stopped);
    async end() is void {
        let process = Process(command: InheritedCommand(program: Path("sleep"), arguments: ["0.05"]));
        await process.exit();
        stopped.set();
    }
}
async main() is int {
    let stopped = Event();
    let child = spawn Child(stopped: stopped).end();
    Stdout().writeln(await Table(stopped: stopped).busy());
    await child;
    0;
}
"#);
    assert_eq!(printed, "served\n");
}
