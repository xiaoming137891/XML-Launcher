//! Windows' libarchive runtime (also used by bsdtar). Load only from System32,
//! and report missing symbols without preventing the launcher itself from running.
use super::*;
use std::{ffi::c_void, os::windows::ffi::OsStrExt, ptr};
type Ptr = *mut c_void;
struct Reader(
    Ptr,
    unsafe extern "C" fn(Ptr, *mut u8, usize) -> isize,
    unsafe extern "C" fn(Ptr) -> i32,
);
impl Read for Reader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        // SAFETY: reader is live and owned by this instance, buffer has `len` writable bytes.
        let n = unsafe { (self.1)(self.0, buf.as_mut_ptr(), buf.len()) };
        usize::try_from(n)
            .map_err(|_| io::Error::other("读取 7Z / RAR 失败，请确认文件完整、未加密且未分卷"))
    }
}
impl Drop for Reader {
    fn drop(&mut self) {
        unsafe {
            (self.2)(self.0);
        }
    }
}
pub(super) fn read(src: &Path, visit: &mut Visitor<'_>) -> AppResult<()> {
    let file: Vec<_> = src.as_os_str().encode_wide().chain([0]).collect();
    // SAFETY: the module outlives Reader and all function pointers. Entry and its
    // wide name are borrowed only until the next call to archive_read_next_header.
    unsafe {
        let lib = libloading::os::windows::Library::load_with_flags("archiveint.dll", 0x800)
            .map_err(|_| param("此 Windows 缺少解压组件，请先手动解压再导入文件夹"))?;
        macro_rules! api {($n:ident,($($arg:ty),*) -> $ret:ty)=>{*lib.get::<unsafe extern "C" fn($($arg),*)->$ret>(stringify!($n).as_bytes()).map_err(|_|param("此系统解压组件版本过旧，请先解压再导入"))?}}
        let new = api!(archive_read_new,()->Ptr);
        let free = api!(archive_read_free,(Ptr)->i32);
        let data = api!(archive_read_data,(Ptr,*mut u8,usize)->isize);
        let next = api!(archive_read_next_header,(Ptr,*mut Ptr)->i32);
        let name = api!(archive_entry_pathname_w,(Ptr)->*const u16);
        let size = api!(archive_entry_size,(Ptr)->i64);
        let kind = api!(archive_entry_filetype,(Ptr)->u32);
        let hard = api!(archive_entry_hardlink_w,(Ptr)->*const u16);
        let encrypted = api!(archive_entry_is_encrypted,(Ptr)->i32);
        let a = new();
        require(!a.is_null(), "无法初始化解压组件")?;
        let mut reader = Reader(a, data, free);
        api!(archive_read_support_format_7zip,(Ptr)->i32)(a);
        api!(archive_read_support_format_rar,(Ptr)->i32)(a);
        api!(archive_read_support_format_rar5,(Ptr)->i32)(a);
        require(
            api!(archive_read_open_filename_w,(Ptr,*const u16,usize)->i32)(a, file.as_ptr(), 65536)
                == 0,
            "无法打开 7Z 或 RAR 文件",
        )?;
        loop {
            check()?;
            let mut e = ptr::null_mut();
            let status = next(a, &mut e);
            if status == 1 {
                break;
            }
            require(
                status == 0 && !e.is_null(),
                "压缩包损坏或加密，仅支持单卷未加密包",
            )?;
            if kind(e) == 0o040000 {
                continue;
            }
            require(
                kind(e) == 0o100000 && hard(e).is_null() && encrypted(e) == 0 && size(e) >= 0,
                "不支持压缩包中的链接、加密或分卷文件",
            )?;
            let p = name(e);
            require(!p.is_null(), "无法识别文件名")?;
            let mut len = 0;
            while *p.add(len) != 0 {
                len += 1;
                require(len <= 32767, "文件名过长")?;
            }
            let n = String::from_utf16(std::slice::from_raw_parts(p, len)).map_err(err)?;
            visit(n, size(e) as u64, &mut reader)?;
        }
    }
    Ok(())
}
