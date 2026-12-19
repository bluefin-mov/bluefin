// Metres in the chair frame. The upholstery mesh and the offline cloth
// solver must agree on every landing surface, including the arm caps.
pub const CUSHIONS: [([f32; 3], [f32; 3]); 5] = [
    ([2.315, 0.272, -1.352], [0.947, 0.437, 0.867]),
    ([2.315, 0.501, -1.316], [0.894, 0.216, 0.762]),
    ([2.315, 0.906, -1.681], [0.916, 0.89, 0.301]),
    ([1.907, 0.541, -1.312], [0.167, 0.413, 0.824]),
    ([2.723, 0.541, -1.312], [0.167, 0.413, 0.824]),
];
pub const COLS: usize = 38;
pub const ROWS: usize = 94;
pub const STEP: f32 = 0.025;
