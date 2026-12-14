//! Virtual shadow maps: how much the next pass has to do, from how much the last one left it
//! (`virtual_shadows.rs`). In a pass of its own: what another reads as its arguments it may not be given to
//! write into as well.

@group(0) @binding(0) var<storage, read_write> counts: array<atomic<u32>>;
@group(0) @binding(1) var<storage, read_write> arguments: array<u32>;

struct Constants {
    stage: u32,
    /// For `NODES`: which half of the queue is read next.
    half_read: u32,
}
var<immediate> constants: Constants;

/// Most entries of the queues (`virtual_shadows.rs`).
const chunk_slots: u32 = u32(constants::CHUNK_SLOTS);
const node_slots: u32 = u32(constants::NODE_SLOTS);
const cluster_slots: u32 = u32(constants::CLUSTER_SLOTS);
const raster_slots: u32 = u32(constants::RASTER_SLOTS);

const WIDEST: u32 = 32768u;

@compute
@workgroup_size(1)
fn fill_arguments() {
    switch constants.stage {
        case 0u: { // pages to be cleared
            let n = atomicLoad(&counts[3]);
            arguments[0] = select(0u, 64u, n > 0u);
            arguments[1] = max(n, 1u);
            arguments[2] = 1u;
            // (and afterwards to be summed up, one a workgroup)
            arguments[24] = n;
            arguments[25] = 1u;
            arguments[26] = 1u;
        }
        case 1u: { // chunks of instances, one a workgroup
            arguments[4] = min(atomicLoad(&counts[4]), chunk_slots);
            arguments[5] = 1u;
            arguments[6] = 1u;
        }
        case 2u: { // nodes, sixteen a workgroup; and the other half empty for what comes of them
            arguments[8] = (min(atomicLoad(&counts[5u + constants.half_read]), node_slots) + 15u) / 16u;
            arguments[9] = 1u;
            arguments[10] = 1u;
            atomicStore(&counts[6u - constants.half_read], 0u);
        }
        case 3u: { // clusters, 128 a workgroup
            arguments[12] = (min(atomicLoad(&counts[7]), cluster_slots) + 127u) / 128u;
            arguments[13] = 1u;
            arguments[14] = 1u;
        }
        default: { // clusters to be rasterized: in software one a workgroup, in hardware one an instance
            let software = min(atomicLoad(&counts[8]), raster_slots);
            let rows = (software + WIDEST - 1u) / WIDEST;
            arguments[16] = select(software, WIDEST, rows > 1u);
            arguments[17] = max(rows, 1u);
            arguments[18] = 1u;
            arguments[20] = 128u * 3u;
            arguments[21] = min(atomicLoad(&counts[9]), raster_slots - software);
            arguments[22] = 0u;
            arguments[23] = 0u;
        }
    }
}
