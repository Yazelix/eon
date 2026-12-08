use std::marker::PhantomData;

pub(super) trait WriteBytes {
    type Output;

    fn write_bytes(&mut self, bytes: &[u8]) -> Self::Output;

    fn u8(&mut self, value: u8) -> Self::Output {
        self.write_bytes(&[value])
    }

    fn u16(&mut self, value: u16) -> Self::Output {
        self.write_bytes(&value.to_le_bytes())
    }

    fn i16(&mut self, value: i16) -> Self::Output {
        self.write_bytes(&value.to_le_bytes())
    }

    fn u32(&mut self, value: u32) -> Self::Output {
        self.write_bytes(&value.to_le_bytes())
    }

    fn i32(&mut self, value: i32) -> Self::Output {
        self.write_bytes(&value.to_le_bytes())
    }

    fn u64(&mut self, value: u64) -> Self::Output {
        self.write_bytes(&value.to_le_bytes())
    }
}

impl WriteBytes for Vec<u8> {
    type Output = ();

    fn write_bytes(&mut self, bytes: &[u8]) {
        self.extend_from_slice(bytes);
    }
}

pub(super) trait ReadError {
    const TRUNCATED: Self;

    fn trailing_bytes(count: usize) -> Self;
}

pub(super) struct Reader<'a, E> {
    bytes: &'a [u8],
    offset: usize,
    error: PhantomData<E>,
}

impl<'a, E: ReadError> Reader<'a, E> {
    pub(super) fn new(bytes: &'a [u8]) -> Self {
        Self {
            bytes,
            offset: 0,
            error: PhantomData,
        }
    }

    pub(super) fn consumed(&self) -> usize {
        self.offset
    }

    pub(super) fn take(&mut self, length: usize) -> Result<&'a [u8], E> {
        let end = self.offset.checked_add(length).ok_or(E::TRUNCATED)?;
        let bytes = self.bytes.get(self.offset..end).ok_or(E::TRUNCATED)?;
        self.offset = end;
        Ok(bytes)
    }

    pub(super) fn rest(&mut self) -> &'a [u8] {
        let remaining = &self.bytes[self.offset..];
        self.offset = self.bytes.len();
        remaining
    }

    pub(super) fn finish(self) -> Result<(), E> {
        let count = self.bytes.len() - self.offset;
        if count == 0 {
            Ok(())
        } else {
            Err(E::trailing_bytes(count))
        }
    }

    fn array<const N: usize>(&mut self) -> Result<[u8; N], E> {
        self.take(N)?.try_into().map_err(|_| E::TRUNCATED)
    }

    pub(super) fn u8(&mut self) -> Result<u8, E> {
        Ok(self.take(1)?[0])
    }

    pub(super) fn u16(&mut self) -> Result<u16, E> {
        Ok(u16::from_le_bytes(self.array()?))
    }

    pub(super) fn i16(&mut self) -> Result<i16, E> {
        Ok(i16::from_le_bytes(self.array()?))
    }

    pub(super) fn u32(&mut self) -> Result<u32, E> {
        Ok(u32::from_le_bytes(self.array()?))
    }

    pub(super) fn i32(&mut self) -> Result<i32, E> {
        Ok(i32::from_le_bytes(self.array()?))
    }

    pub(super) fn u64(&mut self) -> Result<u64, E> {
        Ok(u64::from_le_bytes(self.array()?))
    }
}
