//! Length-prefixed framing plus a Noise XX encrypted channel over TCP.

use crate::proto::NOISE_PARAMS;
use anyhow::{Context, Result, anyhow, bail};
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::net::tcp::{OwnedReadHalf, OwnedWriteHalf};

const MAX_FRAME: usize = 65535;

async fn write_frame<W: AsyncWriteExt + Unpin>(w: &mut W, data: &[u8]) -> Result<()> {
    w.write_all(&(data.len() as u32).to_be_bytes()).await?;
    w.write_all(data).await?;
    Ok(())
}

async fn read_frame<R: AsyncReadExt + Unpin>(r: &mut R) -> Result<Vec<u8>> {
    let mut len = [0u8; 4];
    r.read_exact(&mut len).await?;
    let len = u32::from_be_bytes(len) as usize;
    if len > MAX_FRAME {
        bail!("frame too large: {len}");
    }
    let mut buf = vec![0u8; len];
    r.read_exact(&mut buf).await?;
    Ok(buf)
}

pub fn generate_keypair() -> Result<([u8; 32], [u8; 32])> {
    let kp = snow::Builder::new(NOISE_PARAMS.parse()?).generate_keypair()?;
    let mut private = [0u8; 32];
    let mut public = [0u8; 32];
    private.copy_from_slice(&kp.private);
    public.copy_from_slice(&kp.public);
    Ok((private, public))
}

/// An encrypted, framed connection. Split into halves so reading and writing can run in
/// separate tasks; both halves share the Noise transport state.
pub struct SecureStream {
    pub reader: SecureReader,
    pub writer: SecureWriter,
    pub remote_key: [u8; 32],
}

pub struct SecureReader {
    r: OwnedReadHalf,
    state: Arc<Mutex<snow::TransportState>>,
}

#[derive(Clone)]
pub struct SecureWriter {
    w: Arc<tokio::sync::Mutex<OwnedWriteHalf>>,
    state: Arc<Mutex<snow::TransportState>>,
}

impl SecureReader {
    pub async fn recv(&mut self) -> Result<Vec<u8>> {
        let frame = read_frame(&mut self.r).await?;
        let mut out = vec![0u8; frame.len()];
        let n = self
            .state
            .lock()
            .map_err(|_| anyhow!("noise state poisoned"))?
            .read_message(&frame, &mut out)
            .context("decrypt")?;
        out.truncate(n);
        Ok(out)
    }
}

impl SecureWriter {
    pub async fn send(&self, plain: &[u8]) -> Result<()> {
        // Hold the socket lock across encrypt+write so nonces hit the wire in order.
        let mut w = self.w.lock().await;
        let mut buf = vec![0u8; plain.len() + 16];
        let n = self
            .state
            .lock()
            .map_err(|_| anyhow!("noise state poisoned"))?
            .write_message(plain, &mut buf)
            .context("encrypt")?;
        write_frame(&mut *w, &buf[..n]).await
    }

    pub async fn shutdown(&self) {
        let _ = self.w.lock().await.shutdown().await;
    }
}

pub async fn handshake(stream: TcpStream, private_key: &[u8; 32], initiator: bool) -> Result<SecureStream> {
    stream.set_nodelay(true).ok();
    let (mut r, mut w) = stream.into_split();
    let builder = snow::Builder::new(NOISE_PARAMS.parse()?).local_private_key(private_key)?;
    let mut hs = if initiator { builder.build_initiator()? } else { builder.build_responder()? };
    let mut buf = vec![0u8; MAX_FRAME];
    let mut payload = vec![0u8; MAX_FRAME];
    // XX: -> e ; <- e, ee, s, es ; -> s, se
    let mut my_turn = initiator;
    while !hs.is_handshake_finished() {
        if my_turn {
            let n = hs.write_message(&[], &mut buf)?;
            write_frame(&mut w, &buf[..n]).await?;
        } else {
            let msg = read_frame(&mut r).await?;
            hs.read_message(&msg, &mut payload)?;
        }
        my_turn = !my_turn;
    }
    let mut remote_key = [0u8; 32];
    remote_key.copy_from_slice(hs.get_remote_static().ok_or_else(|| anyhow!("no remote static key"))?);
    let state = Arc::new(Mutex::new(hs.into_transport_mode()?));
    Ok(SecureStream {
        reader: SecureReader { r, state: state.clone() },
        writer: SecureWriter { w: Arc::new(tokio::sync::Mutex::new(w)), state },
        remote_key,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::net::TcpListener;

    #[tokio::test]
    async fn encrypted_roundtrip() {
        let (ak, apub) = generate_keypair().unwrap();
        let (bk, bpub) = generate_keypair().unwrap();
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = l.local_addr().unwrap();
        let srv = tokio::spawn(async move {
            let (s, _) = l.accept().await.unwrap();
            let mut ss = handshake(s, &bk, false).await.unwrap();
            assert_eq!(ss.remote_key, apub);
            let m = ss.reader.recv().await.unwrap();
            ss.writer.send(&m).await.unwrap();
        });
        let s = TcpStream::connect(addr).await.unwrap();
        let mut cs = handshake(s, &ak, true).await.unwrap();
        assert_eq!(cs.remote_key, bpub);
        cs.writer.send(b"halo dunia").await.unwrap();
        assert_eq!(cs.reader.recv().await.unwrap(), b"halo dunia");
        srv.await.unwrap();
    }
}
