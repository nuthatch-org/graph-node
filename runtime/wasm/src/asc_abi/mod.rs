pub mod class;
pub mod v0_0_4;
pub mod v0_0_5;

#[cfg(test)]
mod tests {
    use super::{v0_0_4, v0_0_5};
    use graph::runtime::AscType;
    use semver::Version;

    #[test]
    fn array_elements_are_packed_little_endian() {
        let values = [0x1234_u16, 0xabcd];
        let expected_content = [0x34, 0x12, 0xcd, 0xab];
        let old = v0_0_4::ArrayBuffer::new(&values).unwrap();
        let new = v0_0_5::ArrayBuffer::new(&values).unwrap();
        assert_eq!(&*old.content, &expected_content);
        assert_eq!(&*new.content, &expected_content);
        assert_eq!(
            u8::slice_to_asc_bytes(&expected_content).unwrap(),
            expected_content
        );
        assert_eq!(u16::slice_to_asc_bytes(&values).unwrap(), expected_content);
        assert!(u8::slice_to_asc_bytes(&[]).unwrap().is_empty());
        assert_eq!(bool::slice_to_asc_bytes(&[true, false]).unwrap(), [1, 0]);

        let old_bytes = old.to_asc_bytes().unwrap();
        let mut old_written = Vec::new();
        old.write_asc_bytes(&mut old_written).unwrap();
        assert_eq!(old_bytes, old_written);

        let new_bytes = new.to_asc_bytes().unwrap();
        let mut new_written = Vec::new();
        new.write_asc_bytes(&mut new_written).unwrap();
        assert_eq!(new_bytes, new_written);
    }

    #[test]
    fn strings_preserve_utf16_units() {
        let units = vec![0x41_u16, 0, 0xd83d, 0xde00];

        let old = v0_0_4::AscString::new(units.clone()).unwrap();
        let old_bytes = old.to_asc_bytes().unwrap();
        let mut old_written = Vec::new();
        old.write_asc_bytes(&mut old_written).unwrap();
        assert_eq!(old_bytes, old_written);
        let decoded =
            <v0_0_4::AscString as AscType>::from_asc_bytes(&old_bytes, &Version::new(0, 0, 4))
                .unwrap();
        assert_eq!(&*decoded.content, &units);
        let truncated = &old_bytes[..old_bytes.len() - 1];
        assert!(
            <v0_0_4::AscString as AscType>::from_asc_bytes(truncated, &Version::new(0, 0, 4))
                .is_err()
        );

        let new = v0_0_5::AscString::new(units.clone()).unwrap();
        let new_bytes = new.to_asc_bytes().unwrap();
        let mut new_written = Vec::new();
        new.write_asc_bytes(&mut new_written).unwrap();
        assert_eq!(new_bytes, new_written);
        let raw: Vec<u8> = units.iter().flat_map(|u| u.to_le_bytes()).collect();
        let decoded =
            <v0_0_5::AscString as AscType>::from_asc_bytes(&raw, &Version::new(0, 0, 5)).unwrap();
        assert_eq!(&*decoded.content, &units);
        assert!(
            <v0_0_5::AscString as AscType>::from_asc_bytes(
                &raw[..raw.len() - 1],
                &Version::new(0, 0, 5)
            )
            .is_err()
        );
    }
}
