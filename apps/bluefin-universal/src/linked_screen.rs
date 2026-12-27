//! Screen transport binding for a device already linked through Bluefin Connect.
//! Identifiers and certificate pins are compared with the current relationship
//! at admission and while the route is open. No device substitution is allowed.
//! This binding does not authenticate a user. The transport must additionally
//! complete personal passkey authentication before admitting screen events.

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Role {
    View,
    Share,
}

/// One review, consumed by its first admission attempt.
/// Private fields and the absence of Clone keep callers from replaying it.
pub struct Selection {
    id: [u8; 32],
    certificate: [u8; 32],
    role: Role,
}

impl Selection {
    pub fn new(id: [u8; 32], certificate: [u8; 32], role: Role) -> Option<Self> {
        if id == [0; 32] || certificate == [0; 32] {
            return None;
        }
        Some(Self { id, certificate, role })
    }

    pub fn role(&self) -> Role {
        self.role
    }

    pub fn admit(self, id: [u8; 32], certificate: [u8; 32], active: bool) -> Option<Grant> {
        if !active || self.id != id || self.certificate != certificate {
            return None;
        }
        Some(Grant { id: self.id, certificate: self.certificate, role: self.role, open: true })
    }
}

/// Transport binding for the reviewed device and role. This is not user
/// authentication. Revoke before retiring a route,
/// unlinking, or replacing a connection. A revoked grant cannot become current.
pub struct Grant {
    id: [u8; 32],
    certificate: [u8; 32],
    role: Role,
    open: bool,
}

impl Grant {
    pub fn role(&self) -> Role {
        self.role
    }

    pub fn current(&self, id: [u8; 32], certificate: [u8; 32], active: bool) -> bool {
        self.open && active && self.id == id && self.certificate == certificate
    }

    pub fn revoke(&mut self) {
        self.open = false;
    }
}
