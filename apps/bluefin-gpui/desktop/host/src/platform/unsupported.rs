pub struct Desktop;
impl Desktop {
    pub fn open(_: Option<super::Bounds>) -> Result<Self, ()> {
        Err(())
    }
    pub fn pointer_on_monitor(&self) -> bool {
        false
    }
    pub fn valid(&self) -> bool {
        false
    }
    pub fn key(&mut self, _: u8, _: bool) -> Result<(), ()> {
        Err(())
    }
    pub fn button(&mut self, _: u8, _: bool) -> Result<(), ()> {
        Err(())
    }
    pub fn motion(&mut self, _: u16, _: u16) -> Result<(), ()> {
        Err(())
    }
    pub fn wheel(&mut self, _: i8) -> Result<(), ()> {
        Err(())
    }
}
