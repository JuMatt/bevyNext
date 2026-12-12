//! Empties a queue of the BVH traversal once a level has read it, for the level after next to fill:
//! its count, and the workgroups that would read it. (Clearing the two buffers from the encoder did
//! it too, but ended the compute pass: every level of every view was a pass and a copy of its own,
//! and a GPU that tiles stands idle for some 65 microseconds between any two.)

@group(0) @binding(0) var<storage, read_write> count: u32;
/// The indirect dispatch's x, y and z.
@group(0) @binding(1) var<storage, read_write> dispatch: array<u32>;

@compute
@workgroup_size(1, 1, 1)
fn empty_queue() {
    count = 0u;
    dispatch[0] = 0u;
}
