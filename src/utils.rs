pub mod buffer {
	#[derive(Default)]
	pub struct Buffer {
		inner: Box<[u8]>,
	}
	
	impl Buffer {
		pub fn new() -> Self {
			Self::default()
		}
		
		pub unsafe fn get(&mut self, size: usize) -> &mut [u8] {
			if size > self.inner.len() {
				self.inner = unsafe {
					// SAFETY: Let the user initialize it
					Box::new_uninit_slice(size).assume_init()
				};
			}
			
			&mut self.inner[0..size]
		}
	}
}

pub mod handler {
	use std::collections::HashMap;
	
	pub struct Handler<T> {
			counter: u64,
			data: HashMap<u64, T>,
	}
	
	impl<T> Handler<T> {
			pub fn new() -> Self {
				Handler {
					counter: 0,
					data: HashMap::new(),
				}
			}
			
			pub fn set_new(&mut self, data: T) -> u64 {
				let handle = self.counter + 1;
				self.counter = handle;
				self.data.insert(handle, data);
				
				handle
			}
			
			#[allow(unused)]
			pub fn get(&mut self, handle: u64) -> Option<&T> {
				self.data.get(&handle)
			}
			
			pub fn get_mut(&mut self, handle: u64) -> Option<&mut T> {
				self.data.get_mut(&handle)
			}
			
			pub fn release(&mut self, handle: u64) {
				self.data.remove(&handle);
			}
	}
}

pub mod misc {
	use std::{
		env::current_dir,
		ffi::{OsStr, OsString},
		fs::create_dir,
		io::ErrorKind,
		path::{Path, PathBuf}
	};
	use anyhow::{Context, Result, anyhow};
	
	pub fn make_mount_dir(source: &Path) -> Result<PathBuf> {
		fn ensure_dir<P: AsRef<Path> + Copy>(path: P) -> Result<()> {
			match create_dir(path) {
				Ok(_) => Ok(()),
				Err(e) => match e.kind() {
					ErrorKind::AlreadyExists => {
						if std::fs::metadata(path)?.is_file() {
							Err(e.into())
						} else {
							Ok(())
						}
					},
					_ => Err(e.into()),
				},
			}
		}
		
		let filename = source.file_name().ok_or(
			anyhow!("Source doesn't have a filename!")
		)?;
		let cur_dir = current_dir().context("Failed to get current directory")?;
		let mount_dir = cur_dir.join(filename);
		if let Ok(()) = ensure_dir(&mount_dir) {
			return Ok(mount_dir);
		}
		let filename: OsString = [filename, OsStr::new(".split")].into_iter().collect();
		let mount_dir = cur_dir.join(&filename);
		ensure_dir(&mount_dir).with_context(|| {
			format!("Failed to create mount point at {:?}", &mount_dir)
		})?;
		
		Ok(mount_dir)
	}
}
