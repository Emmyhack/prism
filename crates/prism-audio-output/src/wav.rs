//! A streaming WAV writer for recorded input: 32-bit float stereo, written
//! block by block, with the header sizes filled in by [`WavWriter::finish`].
//! Float keeps every captured sample exactly, and `FFmpeg` reads it like any
//! other WAV.

use std::fs::File;
use std::io::{self, BufWriter, Seek, SeekFrom, Write};
use std::path::Path;

/// Bytes before the sample data.
const HEADER_BYTES: u32 = 44;
/// Interleaved channels written.
const CHANNELS: u16 = 2;
/// Bytes per frame: two 32-bit floats.
const FRAME_BYTES: u32 = 8;

/// Writes interleaved stereo frames to a WAV file.
#[derive(Debug)]
pub struct WavWriter {
    file: BufWriter<File>,
    frames: u64,
}

impl WavWriter {
    /// Creates `path` (replacing any file there) at `sample_rate` frames per
    /// second.
    ///
    /// # Errors
    ///
    /// Returns the I/O error when the file cannot be created or written.
    pub fn create(path: &Path, sample_rate: u32) -> io::Result<Self> {
        let mut file = BufWriter::new(File::create(path)?);
        file.write_all(&header(sample_rate, 0))?;
        Ok(Self { file, frames: 0 })
    }

    /// Appends whole frames from `stereo`.
    ///
    /// # Errors
    ///
    /// Returns the I/O error when the samples cannot be written.
    pub fn write(&mut self, stereo: &[f32]) -> io::Result<()> {
        for frame in stereo.chunks_exact(2) {
            self.file.write_all(&frame[0].to_le_bytes())?;
            self.file.write_all(&frame[1].to_le_bytes())?;
        }
        self.frames += (stereo.len() / 2) as u64;
        Ok(())
    }

    /// Frames written so far.
    #[must_use]
    pub const fn frames(&self) -> u64 {
        self.frames
    }

    /// Fills in the header sizes and closes the file, returning the frames
    /// written.
    ///
    /// # Errors
    ///
    /// Returns the I/O error when the header cannot be updated, or when the
    /// data outgrows what a WAV header can describe (4 GiB).
    pub fn finish(mut self) -> io::Result<u64> {
        let data = u32::try_from(self.frames * u64::from(FRAME_BYTES))
            .ok()
            .filter(|bytes| bytes.checked_add(HEADER_BYTES - 8).is_some())
            .ok_or_else(|| io::Error::other("the recording is too long for one WAV file"))?;
        self.file.flush()?;
        let file = self.file.get_mut();
        file.seek(SeekFrom::Start(4))?;
        file.write_all(&(data + HEADER_BYTES - 8).to_le_bytes())?;
        file.seek(SeekFrom::Start(u64::from(HEADER_BYTES) - 4))?;
        file.write_all(&data.to_le_bytes())?;
        file.sync_all()?;
        Ok(self.frames)
    }
}

/// A 44-byte header for float stereo at `sample_rate` with `data` bytes.
fn header(sample_rate: u32, data: u32) -> [u8; HEADER_BYTES as usize] {
    let mut header = [0_u8; HEADER_BYTES as usize];
    let mut at = 0;
    let mut put = |bytes: &[u8]| {
        header[at..at + bytes.len()].copy_from_slice(bytes);
        at += bytes.len();
    };
    put(b"RIFF");
    put(&(data + HEADER_BYTES - 8).to_le_bytes());
    put(b"WAVEfmt ");
    put(&16_u32.to_le_bytes());
    // Format 3: IEEE float.
    put(&3_u16.to_le_bytes());
    put(&CHANNELS.to_le_bytes());
    put(&sample_rate.to_le_bytes());
    put(&(sample_rate * FRAME_BYTES).to_le_bytes());
    put(&u16::try_from(FRAME_BYTES).unwrap_or(8).to_le_bytes());
    put(&32_u16.to_le_bytes());
    put(b"data");
    put(&data.to_le_bytes());
    header
}

#[cfg(test)]
mod tests {
    use super::WavWriter;

    #[test]
    fn a_finished_file_describes_its_float_stereo_frames() -> Result<(), Box<dyn std::error::Error>>
    {
        let folder = std::env::temp_dir().join(format!("prism-wav-{}", std::process::id()));
        std::fs::create_dir_all(&folder)?;
        let path = folder.join("take.wav");
        let mut writer = WavWriter::create(&path, 44_100)?;
        writer.write(&[0.5, -0.5, 0.25, 0.0])?;
        writer.write(&[1.0, -1.0])?;
        assert_eq!(writer.frames(), 3);
        assert_eq!(writer.finish()?, 3);
        let bytes = std::fs::read(&path)?;
        std::fs::remove_dir_all(&folder)?;
        let word = |at: usize| -> Result<u32, Box<dyn std::error::Error>> {
            Ok(u32::from_le_bytes(
                bytes.get(at..at + 4).ok_or("short")?.try_into()?,
            ))
        };
        assert_eq!(bytes.len(), 44 + 24);
        assert_eq!(&bytes[..4], b"RIFF");
        assert_eq!(word(4)?, 36 + 24);
        assert_eq!(&bytes[8..16], b"WAVEfmt ");
        assert_eq!(word(20)? & 0xffff, 3, "IEEE float");
        assert_eq!(word(24)?, 44_100);
        assert_eq!(word(40)?, 24);
        assert_eq!(bytes[44..48], 0.5_f32.to_le_bytes());
        assert_eq!(bytes[64..68], (-1.0_f32).to_le_bytes());
        Ok(())
    }
}
