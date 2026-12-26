// Match the shared player while preserving one native decoder and its timeline.
exports.controlDelay = menu => menu ? 12000 : 4000;
exports.seekTarget = (position, duration, delta) => {
  if (![position, duration, delta].every(Number.isFinite) || duration <= 0) return null;
  return Math.max(0, Math.min(duration, position + delta));
};
exports.controlPress = (visible, reveal, action) => {
  reveal();
  // Center wakes a hidden control without unexpectedly executing it.
  return visible ? action() : Promise.resolve();
};
