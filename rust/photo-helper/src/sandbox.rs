//! What this process may do. The service that starts it holds the site's secrets and runs as the same user, so the photo's code must reach
//! neither its files, its memory, nor the network.

#[cfg(target_os = "linux")]
pub use linux::{Memory, close, limit};

/// On a developer's Mac there is no sandbox. The server is Linux.
#[cfg(not(target_os = "linux"))]
pub fn limit() -> Result<(), String> {
    Ok(())
}
#[cfg(not(target_os = "linux"))]
pub fn close() -> Result<(), String> {
    Ok(())
}
#[cfg(not(target_os = "linux"))]
pub struct Memory;
#[cfg(not(target_os = "linux"))]
impl Memory {
    pub fn open() -> Result<Self, String> {
        Ok(Self)
    }
    pub fn may_have_run_out(self) -> bool {
        false
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use std::collections::BTreeMap;
    use std::fs::File;
    use std::io::Read;

    use rustix::process::{Resource, Rlimit, getpid, setrlimit};
    use seccompiler::{
        BpfProgram, SeccompAction, SeccompCmpArgLen, SeccompCmpOp, SeccompCondition, SeccompFilter,
        SeccompRule, TargetArch, apply_filter_all_threads,
    };

    /// Address space. The program and libvips take about 100 MB of it before a photo comes.
    const MEMORY: u64 = 1024 * 1024 * 1024;
    const CPU_SECONDS: u64 = 40;
    /// Threads, of this user on the whole machine: the kernel counts them so, and only here is the count a limit. The service, its photo
    /// processes and the other slot of a deploy stay far below it, and it is half of what the container may have (`pids_limit`), so the
    /// service can always start its own.
    const THREADS: u64 = 128;
    /// The most a decoder of photos asks for in one piece: 50 million pixels, four channels of 16 bits. A drawing is painted tile by tile.
    const ONE_PIECE: u64 = 400_000_000;

    /// How much address space this process ever had, by the kernel's word. While a piece of the largest size would still have fitted, no
    /// decoder can have been refused one, whatever its error says.
    pub struct Memory(File);

    impl Memory {
        /// ⚠️ Before [`close`]: afterwards no file can be opened. The kernel writes the text when it is read.
        pub fn open() -> Result<Self, String> {
            let status = File::open("/proc/self/status");
            status.map(Self).map_err(|error| format!("memory: {error}"))
        }

        /// Also true when nobody can say.
        pub fn may_have_run_out(mut self) -> bool {
            let mut status = String::new();
            let read = self.0.read_to_string(&mut status);
            let most = read.ok().and_then(|_| most_ever(&status));
            most.is_none_or(|most| most + ONE_PIECE > MEMORY)
        }
    }

    /// `VmPeak`, in bytes.
    pub fn most_ever(status: &str) -> Option<u64> {
        let line = status
            .lines()
            .find_map(|line| line.strip_prefix("VmPeak:"))?;
        let kib: u64 = line.trim().strip_suffix("kB")?.trim().parse().ok()?;
        kib.checked_mul(1024)
    }

    /// Before libvips starts.
    pub fn limit() -> Result<(), String> {
        let most = |what, value| {
            let value = Some(value);
            setrlimit(
                what,
                Rlimit {
                    current: value,
                    maximum: value,
                },
            )
            .map_err(|error| format!("limit {what:?}: {error}"))
        };
        most(Resource::As, MEMORY)?;
        most(Resource::Cpu, CPU_SECONDS)?;
        most(Resource::Core, 0)?;
        most(Resource::Fsize, 0)?;
        most(Resource::Nofile, 32)?;
        most(Resource::Nproc, THREADS)?;
        // When the container is out of memory the kernel ends this process, never the service. (`Fsize` counts for files only.)
        std::fs::write("/proc/self/oom_score_adj", "1000")
            .map_err(|error| format!("oom_score_adj: {error}"))
    }

    /// All that a running libvips needs once its library is loaded. What is not here fails with "not permitted": no file is opened, no
    /// connection, no program, no signal to another process.
    const ALLOWED: [i64; 33] = [
        libc::SYS_read,
        libc::SYS_readv,
        libc::SYS_write,
        libc::SYS_writev,
        libc::SYS_close,
        libc::SYS_fstat,
        libc::SYS_lseek,
        libc::SYS_mmap,
        libc::SYS_munmap,
        libc::SYS_mremap,
        libc::SYS_mprotect,
        libc::SYS_madvise,
        libc::SYS_brk,
        libc::SYS_futex,
        libc::SYS_poll,
        libc::SYS_ppoll,
        libc::SYS_getpid,
        libc::SYS_gettid,
        libc::SYS_getrandom,
        libc::SYS_getrusage,
        libc::SYS_clock_gettime,
        libc::SYS_clock_nanosleep,
        libc::SYS_nanosleep,
        libc::SYS_sched_getaffinity,
        libc::SYS_sched_yield,
        libc::SYS_rt_sigaction,
        libc::SYS_rt_sigprocmask,
        libc::SYS_rt_sigreturn,
        libc::SYS_sigaltstack,
        libc::SYS_set_robust_list,
        libc::SYS_rseq,
        libc::SYS_exit,
        libc::SYS_exit_group,
    ];

    /// Shuts the door for this process and every thread of it. It cannot be opened again.
    pub fn close() -> Result<(), String> {
        close_or().map_err(|error| format!("sandbox: {error}"))
    }

    fn close_or() -> Result<(), seccompiler::Error> {
        // SYS_* is an i64 on every target this is built for.
        let mut rules: BTreeMap<i64, Vec<SeccompRule>> =
            ALLOWED.iter().map(|call| (*call, Vec::new())).collect();
        let only = |argument, operator, value| {
            let condition =
                SeccompCondition::new(argument, SeccompCmpArgLen::Qword, operator, value)?;
            SeccompRule::new(vec![condition])
        };
        let own = u64::from(getpid().as_raw_nonzero().get().unsigned_abs());
        // abort() of this process, not of another.
        rules.insert(libc::SYS_tgkill, vec![only(0, SeccompCmpOp::Eq, own)?]);
        // A thread, never a process.
        let thread = libc::CLONE_THREAD.unsigned_abs().into();
        rules.insert(
            libc::SYS_clone,
            vec![only(0, SeccompCmpOp::MaskedEq(thread), thread)?],
        );
        // A thread's own name, which GLib sets.
        let name = libc::PR_SET_NAME.unsigned_abs().into();
        rules.insert(libc::SYS_prctl, vec![only(0, SeccompCmpOp::Eq, name)?]);

        // Refused by a filter of its own, below.
        rules.insert(libc::SYS_clone3, Vec::new());

        let arch = TargetArch::try_from(std::env::consts::ARCH)?;
        let no = SeccompAction::Errno(libc::EPERM.unsigned_abs());
        let door = SeccompFilter::new(rules, no, SeccompAction::Allow, arch)?;
        // Its flags lie in memory, where a filter cannot look. "Not there" makes glibc take `clone`.
        let missing = SeccompAction::Errno(libc::ENOSYS.unsigned_abs());
        let clone3 = BTreeMap::from([(libc::SYS_clone3, Vec::new())]);
        let clone3 = SeccompFilter::new(clone3, SeccompAction::Allow, missing, arch)?;
        // The door is last: it forbids the call that sets a filter.
        let (first, second): (BpfProgram, BpfProgram) = (clone3.try_into()?, door.try_into()?);
        apply_filter_all_threads(&first)?;
        apply_filter_all_threads(&second)?;
        Ok(())
    }
}

#[cfg(all(test, target_os = "linux"))]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::io::ErrorKind::PermissionDenied;
    use std::net::{TcpStream, UdpSocket};
    use std::{fs, process::Command, thread};

    /// ⚠️ The only test here that shuts the door: it stays shut for the whole test program.
    #[test]
    fn nothing_is_in_reach() {
        let parent = rustix::process::getppid().unwrap();
        let reach = || {
            [
                fs::read("/proc/self/environ").err().map(|e| e.kind()),
                fs::write("/tmp/eno-photo-test", "x")
                    .err()
                    .map(|e| e.kind()),
                fs::read_dir("/").err().map(|e| e.kind()),
                UdpSocket::bind("127.0.0.1:0").err().map(|e| e.kind()),
                TcpStream::connect("127.0.0.1:9").err().map(|e| e.kind()),
                Command::new("/bin/true").status().err().map(|e| e.kind()),
                rustix::process::test_kill_process(parent)
                    .err()
                    .map(|e| e.kind()),
            ]
        };
        let before = reach();
        // Nobody listens on port 9; all else can be done.
        assert_eq!(before.iter().flatten().count(), 1, "{before:?}");
        super::limit().unwrap();
        let (roomy, tight) = (super::Memory::open(), super::Memory::open());
        super::close().unwrap();
        assert_eq!(reach(), [Some(PermissionDenied); 7]);
        // What drawing needs still works, in every thread.
        let sum = thread::spawn(|| {
            vec![1_u8; 50_000_000]
                .iter()
                .map(|b| u64::from(*b))
                .sum::<u64>()
        });
        assert_eq!(sum.join().unwrap(), 50_000_000);
        // The kernel still tells how much there was.
        assert!(!roomy.unwrap().may_have_run_out());
        drop(std::hint::black_box(Vec::<u8>::with_capacity(700_000_000)));
        assert!(tight.unwrap().may_have_run_out());
        // Threads, but not many of them at once.
        let (hold, held) = std::sync::mpsc::channel::<()>();
        let held = std::sync::Arc::new(std::sync::Mutex::new(held));
        let more = || {
            let held = held.clone();
            let wait = move || drop(held.lock().map(|held| held.recv()));
            thread::Builder::new().stack_size(64 * 1024).spawn(wait)
        };
        let many: Vec<_> = (0..1000).map_while(|_| more().ok()).collect();
        assert!(many.len() < 128, "{}", many.len());
        drop(hold);
        for one in many {
            one.join().unwrap();
        }
    }
}
