#[cfg(not(target_pointer_width = "64"))]
compile_error!("Cannot compile to non-64-bit targets due to pointer size restrictions!");

use std::{
	ffi::OsStr,
	fs::metadata,
	os::unix::fs::{MetadataExt, PermissionsExt},
	path::{Path},
	time::{Duration, SystemTime},
};

use anyhow::{Result, anyhow, bail};
use libc;
use fuser::{
	FileAttr,
	FileType,
	Filesystem,
	ReplyData,
	ReplyDirectory,
	ReplyEmpty,
	ReplyEntry,
	ReplyOpen,
	Request,
};

use crate::reader::*;
use crate::utils::handler::Handler;

const TTL: Duration = Duration::from_secs(1);
const BLKSIZE: u32 = 4 * 1024;
const ROOT_INODE: u64 = 1;

pub struct UnfuseFs<'a> {
	file_path: &'a Path,
	chunk_size: u64,
	fs: FsNodeList,
	handler: Handler<DirHandle>,
	reader: FileReader<'a>,
	min_padding: u8,
}

#[derive(Debug)]
struct FsNode {
	name: String,
	attr: FileAttr,
}

struct FsNodeList {
	list: Option<Vec<FsNode>>,
}

#[derive(Debug)]
struct FileMetadata {
	chunk_num: u64,
	final_chunk_size: u64,
	atime: SystemTime,
	mtime: SystemTime,
	crtime: SystemTime,
	perms: u16,
	uid: u32,
	gid: u32,
}

struct DirHandle {
	cur_pos: u64,
}

impl<'a> UnfuseFs<'a> {
	pub fn try_new(input: &'a Path, chunk_size: u64, read_type: ReaderType, min_padding: u8) -> Result<Self> {
		Ok(UnfuseFs {
			file_path: input,
			chunk_size: if chunk_size == 0 {
				bail!("Chunk size must be non-zero!")
			} else {chunk_size},
			fs: FsNodeList {list: None},
			handler: Handler::new(),
			reader: FileReader::try_new(read_type, input)?,
			min_padding: min_padding,
		})
	}
	
	fn refresh_fs(&mut self) -> Result<()> {
		let metadata = self.get_metadata()?;
		let size_blocks = self.chunk_size / u64::from(BLKSIZE);
		let mut list = Vec::with_capacity(metadata.chunk_num as usize);
		list.push(FsNode { // Root node
			name: String::default(),
			attr: FileAttr {
				ino: 1,
				size: 0,
				blocks: 0,
				atime: metadata.atime,
				mtime: metadata.mtime,
				ctime: metadata.mtime,
				crtime: metadata.crtime,
				kind: FileType::Directory,
				// Add `executable` bit if `read` is set, to make the dir traversable
				perm: metadata.perms | ((metadata.perms & 0o444) >> 2),
				nlink: 1,
				uid: metadata.uid,
				gid: metadata.gid,
				rdev: 0,
				blksize: BLKSIZE,
				flags: 0,
			},
		});
		let name = self.file_path
			.file_name().ok_or(anyhow!("File name not found"))?
			.to_str().ok_or(anyhow!("File name is not valid UTF-8"))?
		;
		let digits = std::cmp::max(
			self.min_padding as usize,
			(metadata.chunk_num.ilog10() + 1) as usize,
		);
		for i in 1..=metadata.chunk_num {
			let size;
			let blocks;
			if i == metadata.chunk_num {
				size = metadata.final_chunk_size;
				blocks = size / u64::from(BLKSIZE);
			} else {
				size = self.chunk_size;
				blocks = size_blocks;
			}
			let attr = FileAttr {
				ino: i + 1,
				size: size,
				blocks: blocks,
				atime: metadata.atime,
				mtime: metadata.mtime,
				ctime: metadata.mtime,
				crtime: metadata.crtime,
				kind: FileType::RegularFile,
				perm: metadata.perms,
				nlink: 1,
				uid: metadata.uid,
				gid: metadata.gid,
				rdev: 0,
				blksize: BLKSIZE,
				flags: 0,
			};
			
			list.push(FsNode {
				name: format!("{name}.{i:00$}", digits),
				attr: attr,
			});
		}
		self.fs = FsNodeList {list: Some(list)};
		
		Ok(())
	}
	
	fn get_node(&mut self, inode: u64) -> Result<&FsNode> {
		self.init_nodes()?;
		let list = self.fs.list.as_ref().ok_or(
			anyhow!("FsNodeList is not initialized?!")
		)?;
		let node = list.get((inode - 1) as usize).ok_or(
			anyhow!("Node does not exist")
		)?;
		
		Ok(node)
	}
	
	fn init_nodes(&mut self) -> Result<()> {
		if let None = self.fs.list {
			self.refresh_fs()?;
		}
		
		Ok(())
	}
	
	fn get_metadata(&self) -> Result<FileMetadata> {
		let metadata = metadata(&self.file_path)?;
		let length = metadata.len();
		let reminder = length % self.chunk_size;
		let perfect = reminder == 0;
		let chunks = (length / self.chunk_size) + (if perfect {0} else {1});

		Ok(FileMetadata {
			chunk_num: chunks,
			final_chunk_size: if perfect {self.chunk_size} else {reminder},
			atime: metadata.accessed().unwrap_or(SystemTime::UNIX_EPOCH),
			mtime: metadata.modified().unwrap_or(SystemTime::UNIX_EPOCH),
			crtime: metadata.created().unwrap_or(SystemTime::UNIX_EPOCH),
			// Important: The mode value has both file attributes along with the
			// permissions, however we only need the latter so mask the last 9 bits
			// as mentioned in `man 7 inode` under "The file type and mode"
			perms: (metadata.permissions().mode() & 0x1FF) as u16,
			uid: metadata.uid(),
			gid: metadata.gid(),
		})
	}
}

impl<'a> Filesystem for UnfuseFs<'a> {
	fn getattr(&mut self, _req: &Request<'_>, ino: u64, _fh: Option<u64>, reply: fuser::ReplyAttr) {
		if self.init_nodes().is_err() {
			reply.error(libc::EIO);
			return;
		}
		let node = self.get_node(ino);
		if let Ok(node) = node {
			reply.attr(&TTL, &node.attr);
		} else {
			reply.error(libc::ENOENT);
		}
	}
	
	fn lookup(&mut self, _req: &Request<'_>, parent: u64, name: &OsStr, reply: ReplyEntry) {
		if parent != ROOT_INODE {
			reply.error(libc::ENOENT);
			return;
		}
		if self.init_nodes().is_err() {
			reply.error(libc::EIO);
			return;
		}
		let nodes = self.fs.list.as_ref().expect("nodes present");
		let node = nodes.iter().find(|x| OsStr::new(&x.name) == name);
		if let Some(node) = node {
			reply.entry(&TTL, &node.attr, 0);
		} else {
			reply.error(libc::ENOENT);
		}
	}
	
	fn opendir(&mut self, _req: &Request<'_>, ino: u64, _flags: i32, reply: fuser::ReplyOpen) {
		if ino != ROOT_INODE {
			reply.error(libc::ENOENT);
			return;
		}
		let handle = self.handler.set_new(DirHandle {
			cur_pos: 0,
		});
		reply.opened(handle, 0);
	}
	
	fn readdir(&mut self, _req: &Request<'_>, ino: u64, fh: u64, offset: i64, mut reply: ReplyDirectory) {
		if ino != ROOT_INODE {
			reply.error(libc::ENOENT);
			return;
		}
		if self.init_nodes().is_err() {
			reply.error(libc::EIO);
			return;
		}
		let nodes = self.fs.list.as_ref().expect("nodes present");
		let handle = match self.handler.get_mut(fh) {
			None => {
				reply.error(libc::EINVAL);
				return;
			},
			Some(x) => x,
		};
		let (skip, _) = handle.cur_pos.overflowing_add_signed(offset);
		let nodes = nodes.into_iter().skip(skip as usize + 1);
		for node in nodes {
			let pos = handle.cur_pos + 1;
			let full = reply.add(node.attr.ino, i64::try_from(pos).unwrap_or(i64::MAX), node.attr.kind, OsStr::new(&node.name));
			if full {
				break;
			}
			handle.cur_pos += 1;
		}
		reply.ok();
	}
	
	fn releasedir(&mut self, _req: &Request<'_>, _ino: u64, fh: u64, _flags: i32, reply: ReplyEmpty) {
		self.handler.release(fh);
		reply.ok();
	}
	
	fn open(&mut self, _req: &Request<'_>, _ino: u64, _flags: i32, reply: ReplyOpen) {
		reply.opened(0, libc::O_RDONLY as u32);
	}
	
	fn read(&mut self, _req: &Request<'_>, ino: u64, _fh: u64, offset: i64, size: u32, _flags: i32, _lock_owner: Option<u64>, reply: ReplyData) {
		let start = self.chunk_size * (ino - 2) + offset as u64;
		let data = self.reader.read(start as usize, size as usize);
		reply.data(data);
	}
}
