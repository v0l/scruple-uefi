use alloc::format;
use alloc::string::String;

pub struct Card {
    pub id: String,
    pub location: String,
}

pub fn no_interface(cards: &[Card]) -> String {
    let mut text = String::from("No network interface could be started.\n\n");
    if cards.is_empty() {
        text.push_str("No network cards were found on the PCI bus.\n");
    } else {
        text.push_str("The firmware has no UEFI network driver for these cards:\n");
        for c in cards {
            text.push_str(&format!("  {} at PCI {}\n", c.id, c.location));
        }
        text.push_str("\nLook in the firmware setup for a network stack or PXE boot option, enable it and restart.\n");
    }
    text.push_str("\nPress any key to scan again, or power off.");
    text
}
