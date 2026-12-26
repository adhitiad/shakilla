mod bench;
mod build;
mod lint;
mod qemu;
mod tls_fixture;

use anyhow::Result;
use clap::{Parser, Subcommand};

#[derive(Parser)]
#[command(name = "xtask", about = "Build, lint and run the Shakilla OS image")]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Build userland, initramfs, kernel, and BIOS + UEFI disk images
    Build {
        #[arg(long)]
        release: bool,
    },
    /// Build and boot in QEMU with an attached serial console
    Run {
        #[arg(long, default_value = "bios")]
        firmware: String,
        #[arg(long)]
        release: bool,
        /// Number of virtual CPUs exposed to the guest
        #[arg(long, default_value_t = 1)]
        smp: u32,
        /// Extra arguments passed to qemu-system-x86_64
        #[arg(last = true)]
        qemu_args: Vec<String>,
    },
    /// Build everything and run automated checks in QEMU
    Test {
        #[arg(long, default_value = "bios")]
        firmware: String,
        /// Boot the release build, i.e. the same images the release bundle ships
        #[arg(long)]
        release: bool,
        /// Number of virtual CPUs exposed to the guest
        #[arg(long, default_value_t = 1)]
        smp: u32,
        /// Reuse the images already on disk instead of rebuilding userland,
        /// initramfs and kernel (run `xtask build` first)
        #[arg(long)]
        no_build: bool,
        /// Opt-in crash-kill approximation (not power-loss): kill QEMU after FS_PERSIST_OK then reboot and require FS_REBOOT_PERSIST_OK.
        #[arg(long)]
        crash_persist: bool,
        /// Extra arguments passed to qemu-system-x86_64 (for debugging)
        #[arg(last = true)]
        qemu_args: Vec<String>,
    },
    /// Check the 500-line source limit and basic hygiene
    Lint,
    /// Verify benchmark JSON schema and runner behavior
    VerifyBench,
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    match cli.cmd {
        Cmd::Build { release } => {
            build::build_userland_and_initramfs()?;
            let bios = build::build_images(release, "bios")?;
            println!("BIOS image: {}", bios.display());
            let uefi = build::build_images(release, "uefi")?;
            println!("UEFI image: {}", uefi.display());
        }
        Cmd::Run {
            firmware,
            release,
            smp,
            qemu_args,
        } => {
            build::build_userland_and_initramfs()?;
            qemu::run_interactive(&firmware, release, smp, &qemu_args)?;
        }
        Cmd::Test {
            firmware,
            release,
            smp,
            no_build,
            crash_persist,
            qemu_args,
        } => {
            if !no_build {
                build::build_userland_and_initramfs()?;
            }
            qemu::run_test(&firmware, release, smp, &qemu_args, no_build, crash_persist)?;
        }
        Cmd::Lint => {
            lint::run()?;
        }
        Cmd::VerifyBench => {
            bench::verify_schema()?;
        }
    }
    Ok(())
}
