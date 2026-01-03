use std::{
	fs::File,
	num::NonZero,
	os::unix::fs::FileExt,
	path::Path,
};

use anyhow::{anyhow, Result};
use clap::{
	ValueEnum,
	builder::PossibleValue
};
use nix::sys::mman::{
	mmap,
	MapFlags,
	ProtFlags,
};

use crate::utils::buffer::Buffer;

#[derive(Clone)]
pub enum ReaderType {
	PosixRead,
	MMap,
}

impl Default for ReaderType {
	fn default() -> Self {
		ReaderType::MMap
	}
}

impl ValueEnum for ReaderType {
	fn value_variants<'a>() -> &'a [Self] {
		&[
			ReaderType::PosixRead,
			ReaderType::MMap,
		]
	}
	
	fn to_possible_value(&self) -> Option<PossibleValue> {
		let label = self.to_string();
		let value = PossibleValue::new(label);
		
		Some(match self {
			ReaderType::PosixRead => value.help("Buffered read via standard POSIX `pread`"),
			ReaderType::MMap => value.help("Memory map the file"),
		})
	}
}

impl ToString for ReaderType {
	fn to_string(&self) -> String {
		let label = match self {
			ReaderType::PosixRead => "posix",
			ReaderType::MMap => "mmap",
		};
		
		label.into()
	}
}

pub enum FileReader<'a> {
	PosixRead(PosixRead),
	MMap(MMap<'a>),
}

impl<'a> FileReader<'a> {
	pub fn try_new(r#type: ReaderType, path: &Path) -> Result<Self> {
		Ok(match r#type {
			ReaderType::MMap => MMap::try_new(path)?.into(),
			ReaderType::PosixRead => PosixRead::try_new(path)?.into()
		})
    }
}

impl<'a> From<PosixRead> for FileReader<'a> {
	fn from(value: PosixRead) -> Self {
		Self::PosixRead(value)
	}
}

impl<'a> From<MMap<'a>> for FileReader<'a> {
	fn from(value: MMap<'a>) -> Self {
		Self::MMap(value)
	}
}

impl<'a> FileRead for FileReader<'a> {
	fn read(&mut self, offset: usize, size: usize) -> &[u8] {
		match self {
			FileReader::MMap(x) => x.read(offset, size),
			FileReader::PosixRead(x) => x.read(offset, size),
		}
	}
}

pub trait FileRead {
	fn read(&mut self, offset: usize, size: usize) -> &[u8];
}

pub struct PosixRead {
	file: File,
	buffer: Buffer,
}

impl PosixRead {
	pub fn try_new(path: &Path) -> Result<Self> {
		Ok(Self {
			file: File::open(path)?,
			buffer: Buffer::new(),
		})
	}
}

impl FileRead for PosixRead {
	fn read(&mut self, offset: usize, size: usize) -> &[u8] {
		let buffer = unsafe {self.buffer.get(size)};
		let mut cur_pos = 0;
		loop {
			let slice = &mut buffer[cur_pos..];
			let read_len = self.file.read_at(slice, (offset + cur_pos) as u64).unwrap();
			if read_len == 0 {
				// We reached EOF
				return &buffer[0..=cur_pos];
			}
			cur_pos += read_len;
			if cur_pos == size {break}
		}
		
		buffer
	}
}

pub struct MMap<'a> {
	slice: &'a [u8],
}

impl<'a> MMap<'a> {
	pub fn try_new(path: &Path) -> Result<Self> {
		let file = File::open(path)?;
		let size = file
			.metadata()
			.map(|x|
				NonZero::new(x.len() as usize).ok_or_else(|| {
					anyhow!("File is empty, cannot be mmaped!")
				})
			)??;
		let map = unsafe {
			mmap(
				None,
				size,
				ProtFlags::PROT_READ,
				MapFlags::empty()
					.union(MapFlags::MAP_PRIVATE)
					.union(MapFlags::MAP_NORESERVE),
				file,
				0,
			)?
		};
		let slice = unsafe {
			std::slice::from_raw_parts(map.as_ptr() as *mut u8, size.get())
		};
		
		Ok(Self {
			slice: slice,
		})
	}
}

impl<'a> FileRead for MMap<'a> {
	fn read(&mut self, offset: usize, size: usize) -> &[u8] {
		let end = std::cmp::min(self.slice.len(), offset + size);
		
		&self.slice[offset..end]
	}
}
