use std::{
	path::PathBuf,
};

use anyhow::Result;
use bytesize::ByteSize;
use clap::Parser;
use fuser::MountOption;
use pretty_env_logger;

use unfusefs::{
	UnfuseFs,
	ReaderType,
	make_mount_dir,
};

#[derive(Parser)]
#[command(version, about)]
struct Cli {
	/// Source file to unfuse (split) into chunks
	file: PathBuf,
	/// Mount point for the FUSE filesystem
	/// 
	/// Defaults to a directory in the current (working) directory with the
	/// same name as the source, optionally appended with a `.split` suffix
	/// to prevent conflict.
	mount_point: Option<PathBuf>,
	
	#[arg(short, long, default_value = "2 GB")]
	/// Max size of each chunk
	size: ByteSize,
	/// Method to read the file
	#[arg(short = 'm', long, default_value_t)]
	read_method: ReaderType,
	
	/// Minimum padding for the appended chunk number
	#[arg(short = 'p', long, default_value_t = 2)]
	min_padding: u8,
}

fn main() -> Result<()> {
	let args = Cli::parse();
	let source = &args.file;
	let mount_point = &match args.mount_point {
		Some(x) => x,
		None => make_mount_dir(source)?,
	};
	let chunk_size = args.size;
	println!("Chunk Size: {chunk_size} ({} bytes)", chunk_size.0);
	println!("Mounting {source:?} to {mount_point:?}");
	
	pretty_env_logger::init();
	
	let fs = UnfuseFs::try_new(
		source,
		chunk_size.0,
		args.read_method,
		args.min_padding,
	)?;
	let _ = fuser::mount2(fs, mount_point, &[
		MountOption::RO,
		MountOption::AllowOther,
		MountOption::AutoUnmount,
		MountOption::DefaultPermissions,
	]);
	
	Ok(())
}
