// Offline only. Read one Rust scene from stdin, return 16 linear floats per
// receiver to the Rust packer. Device and timing diagnostics go to stderr.
#import <Foundation/Foundation.h>
#import <Metal/Metal.h>
#include <cstdio>
#include <cstdlib>
#include <cstring>

static void require(bool ok, const char *what, NSError *error = nil) {
    if (!ok) {
        fprintf(stderr, "%s %s\n", what, error ? error.localizedDescription.UTF8String : "");
        exit(1);
    }
}

static void complete(id<MTLCommandBuffer> cmd) {
    [cmd commit];
    [cmd waitUntilCompleted];
    require(cmd.status == MTLCommandBufferStatusCompleted, "GPU task failed", cmd.error);
}

static id<MTLBuffer> readBuffer(id<MTLDevice> gpu, size_t bytes) {
    auto buffer = [gpu newBufferWithLength:bytes options:MTLResourceStorageModeShared];
    require(buffer && fread(buffer.contents, 1, bytes, stdin) == bytes, "Missing scene data");
    return buffer;
}

// Every face carries three float4 corner records and one RGB reflectance.
// Primitive IDs index the original face records in the same order.
static id<MTLAccelerationStructure> build(id<MTLCommandQueue> queue, id<MTLBuffer> faces,
                                         size_t start, size_t count) {
    auto gpu = queue.device;
    auto points = [gpu newBufferWithLength:count*48 options:MTLResourceStorageModeShared];
    require(points != nil, "Cannot allocate ray geometry");
    for (size_t i = 0; i < count; ++i)
        memcpy((char *)points.contents + 48*i, (char *)faces.contents + 64*(start+i), 48);
    auto mesh = [MTLAccelerationStructureTriangleGeometryDescriptor descriptor];
    mesh.vertexBuffer = points;
    mesh.vertexFormat = MTLAttributeFormatFloat3;
    mesh.vertexStride = 16;
    mesh.triangleCount = count;
    mesh.opaque = YES;
    auto desc = [MTLPrimitiveAccelerationStructureDescriptor descriptor];
    desc.geometryDescriptors = @[mesh];
    auto sizes = [gpu accelerationStructureSizesWithDescriptor:desc];
    auto structure = [gpu newAccelerationStructureWithSize:sizes.accelerationStructureSize];
    auto scratch = [gpu newBufferWithLength:sizes.buildScratchBufferSize options:MTLResourceStorageModePrivate];
    require(structure && scratch, "Cannot allocate acceleration structure");
    auto cmd = [queue commandBuffer];
    auto encoder = [cmd accelerationStructureCommandEncoder];
    [encoder buildAccelerationStructure:structure descriptor:desc scratchBuffer:scratch scratchBufferOffset:0];
    [encoder endEncoding];
    complete(cmd);
    return structure;
}

int main(int argc, const char **argv) {
    @autoreleasepool {
        auto gpu = MTLCreateSystemDefaultDevice();
        require(gpu && gpu.supportsRaytracing, "Ray tracing unavailable");
        auto queue = [gpu newCommandQueue];
        NSError *error = nil;
        NSString *path = [@(argv[0]).stringByDeletingLastPathComponent stringByAppendingPathComponent:@"transport.metal"];
        auto src = [NSString stringWithContentsOfFile:path encoding:NSUTF8StringEncoding error:&error];
        require(src != nil, "Cannot read transport.metal", error);
        const bool fixtures = argc == 2 && strcmp(argv[1], "--fixtures") == 0;
        const bool histogram = argc == 2 && strcmp(argv[1], "--bounces") == 0;
        require(argc == 1 || fixtures || histogram || (argc == 2 && strcmp(argv[1], "--check") == 0),
                "Expected --check, --fixtures, --bounces or no option");
        const size_t stride = fixtures ? 128 : 64;
        auto opts = [MTLCompileOptions new];
        if (fixtures) opts.preprocessorMacros = @{@"FIXTURES": @1};
        if (histogram) opts.preprocessorMacros = @{@"BOUNCES": @1};
        auto lib = [gpu newLibraryWithSource:src options:opts error:&error];
        require(lib != nil, "Metal shader failed", error);
        auto pipe = [gpu newComputePipelineStateWithFunction:[lib newFunctionWithName:@"transport"] error:&error];
        require(pipe && pipe.maxTotalThreadsPerThreadgroup >= 64 && pipe.threadExecutionWidth == 32,
                "Expected a Metal device with two 32-lane SIMD groups per receiver", error);
        if (argc == 2 && strcmp(argv[1], "--check") == 0) return 0;
        uint32_t h[5];
        require(fread(h, 1, sizeof(h), stdin) == sizeof(h) && !memcmp(h, "BFM1", 4), "Invalid scene");
        auto [magic, count, nfaces, cabinet, nlights] = h;
        require(count && count <= 65536 && nfaces && nfaces <= 500000 && cabinet <= 100000 &&
                nlights && nlights <= (fixtures ? 32 : 256), "Invalid mesh counts");
        auto receivers = readBuffer(gpu, 32 * count);
        auto lights = readBuffer(gpu, 48 * nlights);
        auto faces = readBuffer(gpu, 64 * (nfaces + cabinet));
        auto output = [gpu newBufferWithLength:count*stride options:MTLResourceStorageModeShared];
        require(output != nil, "Cannot allocate output");
        auto room = build(queue, faces, 0, nfaces + cabinet);
        auto tube = cabinet ? build(queue, faces, nfaces, cabinet) : room;
        double elapsed = 0;
        // Bound the time for which any single command can occupy the GPU.
        for (uint32_t base = 0; base < count; base += 512) @autoreleasepool {
            auto cmd = [queue commandBuffer];
            auto encoder = [cmd computeCommandEncoder];
            uint32_t args[] = {base, nfaces, cabinet, nlights};
            [encoder setComputePipelineState:pipe];
            [encoder setBuffer:receivers offset:0 atIndex:0];
            [encoder setBuffer:lights offset:0 atIndex:1];
            [encoder setBuffer:faces offset:0 atIndex:2];
            [encoder setAccelerationStructure:room atBufferIndex:3];
            [encoder setAccelerationStructure:tube atBufferIndex:4];
            [encoder setBuffer:output offset:0 atIndex:5];
            [encoder setBytes:args length:sizeof(args) atIndex:6];
            [encoder dispatchThreadgroups:MTLSizeMake(MIN(512u,count-base),1,1)
                    threadsPerThreadgroup:MTLSizeMake(64,1,1)];
            [encoder endEncoding];
            complete(cmd);
            elapsed += cmd.GPUEndTime - cmd.GPUStartTime;
        }
        fprintf(stderr,"%s: %u emitters, %u faces incl. %u cabinet, %.3f s GPU\n",
                gpu.name.UTF8String,nlights,nfaces+cabinet,cabinet,elapsed);
        require(fwrite(output.contents,stride,count,stdout) == count && fflush(stdout) == 0, "Output failed");
    }
}
