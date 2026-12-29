// Submit the prefix and payload together to TLS, including tiny game
// controls. Vectored writes avoid a second allocation for larger payloads.
pub(crate) async fn write_prefixed(
    tx: &mut (impl tokio::io::AsyncWrite + Unpin + ?Sized),
    header: &[u8],
    frame: &[u8],
) -> std::io::Result<()> {
    use std::io::{ErrorKind, IoSlice};
    use tokio::io::AsyncWriteExt;

    // The fixed stack buffer covers a 4-byte length and up to six
    // controller bytes. Larger records borrow both original slices.
    const INLINE: usize = 10;
    if header.len().saturating_add(frame.len()) <= INLINE {
        let mut control = [0; INLINE];
        let packet = &mut control[..header.len() + frame.len()];
        packet[..header.len()].copy_from_slice(header);
        packet[header.len()..].copy_from_slice(frame);
        tx.write_all(packet).await?;
    } else {
        let mut slices = [IoSlice::new(header), IoSlice::new(frame)];
        let mut remaining = &mut slices[..];
        while !remaining.is_empty() {
            let written = tx.write_vectored(remaining).await?;
            if written == 0 {
                return Err(ErrorKind::WriteZero.into());
            }
            IoSlice::advance_slices(&mut remaining, written);
        }
    }
    Ok(())
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::write_prefixed;
    use std::{
        io::IoSlice,
        pin::Pin,
        task::{Context, Poll},
    };
    use tokio::io::AsyncWrite;

    #[derive(Default)]
    struct Sink {
        bytes: Vec<u8>,
        limit: usize,
        calls: usize,
    }

    impl AsyncWrite for Sink {
        fn poll_write(
            mut self: Pin<&mut Self>,
            _: &mut Context<'_>,
            data: &[u8],
        ) -> Poll<std::io::Result<usize>> {
            self.calls += 1;
            let n = self.limit.min(data.len());
            self.bytes.extend_from_slice(&data[..n]);
            Poll::Ready(Ok(n))
        }
        fn poll_write_vectored(
            mut self: Pin<&mut Self>,
            _: &mut Context<'_>,
            data: &[IoSlice<'_>],
        ) -> Poll<std::io::Result<usize>> {
            self.calls += 1;
            let mut n = 0;
            for slice in data {
                let size = (self.limit - n).min(slice.len());
                self.bytes.extend_from_slice(&slice[..size]);
                n += size;
            }
            Poll::Ready(Ok(n))
        }
        fn is_write_vectored(&self) -> bool {
            true
        }
        fn poll_flush(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<std::io::Result<()>> {
            Poll::Ready(Ok(()))
        }
        fn poll_shutdown(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<std::io::Result<()>> {
            Poll::Ready(Ok(()))
        }
    }

    #[tokio::test]
    async fn media_and_controls_preserve_boundaries_across_partial_writes() {
        for n in [0, 1, 5, 6, crate::protocol::RESPONSE_CHUNK_BYTES] {
            let body = vec![33; n];
            let header = [0, 0, 1, 0, 1];
            for limit in [1, 4, 5, 7, 65_536] {
                let mut sink = Sink {
                    limit,
                    ..Sink::default()
                };
                write_prefixed(&mut sink, &header, &body).await.unwrap();
                assert_eq!(sink.bytes, [&header[..], &body].concat());
                assert_eq!(sink.calls, (n + header.len()).div_ceil(limit));
            }
            assert_eq!(
                write_prefixed(&mut Sink::default(), &header, &body)
                    .await
                    .unwrap_err()
                    .kind(),
                std::io::ErrorKind::WriteZero
            );
        }
    }
}
