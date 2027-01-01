//! 用系统自带的 curl 下载索引和乐谱。内容只放在内存里，断了或停下来都不会留下半截文件。

use crate::lang::tr;
use crate::t;
use anyhow::{Result, anyhow};
use std::io::Read;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{Receiver, TryRecvError, channel};

pub struct Get {
    child: Child,
    parts: Receiver<Vec<u8>>,
    data: Vec<u8>,
}

impl Drop for Get {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Get {
    /// 最多收 max 个字节，再多一个就停：已经知道不对了。
    pub fn start(url: &str, max: u64) -> Result<Get> {
        let mut child = Command::new("curl")
            .args(["-fsSLN", "--connect-timeout", "20", "--speed-time", "30"])
            .arg(url)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| anyhow!(t!("curl: {e}", "无法运行 curl：{e}")))?;
        let (tx, parts) = channel();
        if let Some(out) = child.stdout.take() {
            let mut out = out.take(max + 1);
            std::thread::spawn(move || {
                let mut b = [0; 1 << 14];
                while let Ok(n @ 1..) = out.read(&mut b) {
                    if tx.send(b[..n].to_vec()).is_err() {
                        break;
                    }
                }
            });
        }
        Ok(Get {
            child,
            parts,
            data: vec![],
        })
    }

    pub fn received(&self) -> u64 {
        self.data.len() as u64
    }

    /// 结束后返回全部内容或出错的原因，还没结束时是 None。
    pub fn poll(&mut self) -> Option<Result<Vec<u8>>> {
        loop {
            match self.parts.try_recv() {
                Ok(b) => self.data.extend(b),
                Err(TryRecvError::Empty) => return None,
                Err(TryRecvError::Disconnected) => break,
            }
        }
        let mut why = String::new();
        if let Some(mut e) = self.child.stderr.take() {
            let _ = e.read_to_string(&mut why);
        }
        Some(match self.child.wait().map(|s| s.code()) {
            // 23 是我们收够了不再读
            Ok(Some(0 | 23)) => Ok(std::mem::take(&mut self.data)),
            Ok(Some(5..=7 | 28 | 35)) => Err(anyhow!(tr(
                "Cannot reach the server. Check the network",
                "连不上服务器，请检查网络"
            ))),
            Ok(Some(18 | 52 | 56 | 92)) => {
                Err(anyhow!(tr("The connection broke off", "连接中断了")))
            }
            Ok(Some(22)) => {
                let code = why.trim().rsplit(' ').next().unwrap_or("?").to_string();
                Err(anyhow!(t!(
                    "The server answered with error {code}",
                    "服务器返回错误 {code}"
                )))
            }
            _ => Err(anyhow!(why.trim().replace('\n', " "))),
        })
    }
}
