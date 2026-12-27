//! The part of Vulkan used here, from vulkan_core.h: handles are 64 bits on
//! x64, and names keep the order of the header.

use std::ffi::{CStr, c_char, c_void};

pub type Handle = u64;
type Ptr = *const c_void;

pub const SUCCESS: i32 = 0;
pub const SUBOPTIMAL: i32 = 1_000_001_003;
pub const WHOLE: u64 = u64::MAX;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Extent {
    pub w: u32,
    pub h: u32,
}

macro_rules! tables {
    ($($name:ident { $($field:ident: $kind:ty),* $(,)? })*) => {$(
        #[repr(C)]
        #[derive(Clone, Copy)]
        pub struct $name { $(pub $field: $kind),* }
        impl Default for $name {
            fn default() -> Self {
                // SAFETY: Only numbers and pointers, valid when zero.
                unsafe { std::mem::zeroed() }
            }
        }
    )*};
}
#[cfg(test)]
pub(super) use tables;

tables! {
    SwapchainInfo {
        kind: u32, next: Ptr, flags: u32, surface: Handle, min_images: u32, format: i32, space: i32, extent: Extent,
        layers: u32, usage: u32, sharing: u32, families: u32, family_list: Ptr, transform: u32, alpha: u32, mode: u32,
        clipped: u32, old: Handle,
    }
    PresentInfo {
        kind: u32, next: Ptr, waits: u32, wait_list: *const Handle, chains: u32, chain_list: *const Handle,
        indices: *const u32, results: *mut i32,
    }
    MemoryType { flags: u32, heap: u32 }
    MemoryHeap { size: u64, flags: u32 }
    MemoryProperties { types: u32, type_list: [MemoryType; 32], heaps: u32, heap_list: [MemoryHeap; 16] }
    FamilyProperties { flags: u32, queues: u32, timestamps: u32, granularity: [u32; 3] }
    MemoryNeeds { size: u64, alignment: u64, types: u32 }
    BufferInfo { kind: u32, next: Ptr, flags: u32, size: u64, usage: u32, sharing: u32, families: u32, family_list: Ptr }
    AllocateInfo { kind: u32, next: Ptr, size: u64, memory_type: u32 }
    Attachment {
        flags: u32, format: i32, samples: u32, load: u32, store: u32, stencil_load: u32, stencil_store: u32,
        before: u32, after: u32,
    }
    AttachmentRef { attachment: u32, layout: u32 }
    Subpass {
        flags: u32, bind: u32, inputs: u32, input_list: Ptr, colours: u32, colour_list: *const AttachmentRef,
        resolves: Ptr, depth: Ptr, preserved: u32, preserved_list: Ptr,
    }
    Dependency { from: u32, to: u32, from_stage: u32, to_stage: u32, from_access: u32, to_access: u32, flags: u32 }
    PassInfo {
        kind: u32, next: Ptr, flags: u32, attachments: u32, attachment_list: *const Attachment, subpasses: u32,
        subpass_list: *const Subpass, dependencies: u32, dependency_list: *const Dependency,
    }
    Binding { binding: u32, kind: u32, count: u32, stages: u32, samplers: Ptr }
    SetLayoutInfo { kind: u32, next: Ptr, flags: u32, bindings: u32, binding_list: *const Binding }
    PushRange { stages: u32, offset: u32, size: u32 }
    LayoutInfo {
        kind: u32, next: Ptr, flags: u32, sets: u32, set_list: *const Handle, ranges: u32, range_list: *const PushRange,
    }
    ShaderInfo { kind: u32, next: Ptr, flags: u32, size: usize, code: *const u32 }
    Stage { kind: u32, next: Ptr, flags: u32, stage: u32, module: Handle, name: *const c_char, special: Ptr }
    VertexInput { kind: u32, next: Ptr, flags: u32, bindings: u32, binding_list: Ptr, attributes: u32, attribute_list: Ptr }
    Assembly { kind: u32, next: Ptr, flags: u32, topology: u32, restart: u32 }
    ViewportState { kind: u32, next: Ptr, flags: u32, viewports: u32, viewport_list: Ptr, scissors: u32, scissor_list: Ptr }
    Raster {
        kind: u32, next: Ptr, flags: u32, clamp: u32, discard: u32, polygon: u32, cull: u32, front: u32, bias: u32,
        bias_constant: f32, bias_clamp: f32, bias_slope: f32, line: f32,
    }
    Multisample {
        kind: u32, next: Ptr, flags: u32, samples: u32, shading: u32, min_shading: f32, mask: Ptr, to_coverage: u32, to_one: u32,
    }
    BlendAttachment {
        on: u32, from_colour: u32, to_colour: u32, colour_op: u32, from_alpha: u32, to_alpha: u32, alpha_op: u32, mask: u32,
    }
    Blend {
        kind: u32, next: Ptr, flags: u32, logic: u32, logic_op: u32, attachments: u32,
        attachment_list: *const BlendAttachment, constants: [f32; 4],
    }
    Dynamic { kind: u32, next: Ptr, flags: u32, states: u32, state_list: *const u32 }
    PipelineInfo {
        kind: u32, next: Ptr, flags: u32, stages: u32, stage_list: *const Stage, vertex: *const VertexInput,
        assembly: *const Assembly, tessellation: Ptr, viewport: *const ViewportState, raster: *const Raster,
        multisample: *const Multisample, depth: Ptr, blend: *const Blend, dynamic: *const Dynamic, layout: Handle,
        pass: Handle, subpass: u32, base: Handle, base_index: i32,
    }
    ViewInfo {
        kind: u32, next: Ptr, flags: u32, image: Handle, view: u32, format: i32, components: [u32; 4], aspect: u32,
        mip: u32, mips: u32, layer: u32, layers: u32,
    }
    FramebufferInfo {
        kind: u32, next: Ptr, flags: u32, pass: Handle, attachments: u32, attachment_list: *const Handle, extent: Extent,
        layers: u32,
    }
    CommandPoolInfo { kind: u32, next: Ptr, flags: u32, family: u32 }
    CommandInfo { kind: u32, next: Ptr, pool: Handle, level: u32, count: u32 }
    PoolSize { kind: u32, count: u32 }
    SetPoolInfo { kind: u32, next: Ptr, flags: u32, sets: u32, sizes: u32, size_list: *const PoolSize }
    SetInfo { kind: u32, next: Ptr, pool: Handle, count: u32, layouts: *const Handle }
    BufferRef { buffer: Handle, offset: u64, range: u64 }
    WriteSet {
        kind: u32, next: Ptr, set: Handle, binding: u32, element: u32, count: u32, descriptor: u32, images: Ptr,
        buffers: *const BufferRef, texels: Ptr,
    }
    Area { x: i32, y: i32, extent: Extent }
    PassBegin { kind: u32, next: Ptr, pass: Handle, framebuffer: Handle, area: Area, clears: u32, clear_list: Ptr }
    Begin { kind: u32, next: Ptr, flags: u32, inherited: Ptr }
    Viewport { x: f32, y: f32, w: f32, h: f32, near: f32, far: f32 }
    Submit {
        kind: u32, next: Ptr, waits: u32, wait_list: *const Handle, wait_stages: *const u32, commands: u32,
        command_list: *const Handle, signals: u32, signal_list: *const Handle,
    }
    // VkSemaphoreCreateInfo and VkFenceCreateInfo.
    PlainInfo { kind: u32, next: Ptr, flags: u32 }
}

pub type Present = unsafe extern "system" fn(Handle, *const PresentInfo) -> i32;
pub type CreateSwapchain = unsafe extern "system" fn(Handle, *const SwapchainInfo, Ptr, *mut Handle) -> i32;
pub type DestroySwapchain = unsafe extern "system" fn(Handle, Handle, Ptr);
pub type DestroyDevice = unsafe extern "system" fn(Handle, Ptr);
pub type SurfaceCapabilities = unsafe extern "system" fn(Handle, Handle, *mut c_void) -> i32;
type Create<T> = unsafe extern "system" fn(Handle, *const T, Ptr, *mut Handle) -> i32;
type Destroy = unsafe extern "system" fn(Handle, Handle, Ptr);

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetProcAddress(module: *mut c_void, name: *const u8) -> *mut c_void;
}

pub fn address(vulkan: *mut c_void, name: &CStr) -> Option<usize> {
    // SAFETY: `vulkan` is a loaded module.
    let f = unsafe { GetProcAddress(vulkan, name.as_ptr().cast()) } as usize;
    (f != 0).then_some(f)
}

macro_rules! functions {
    ($all:ident { $($field:ident $name:literal $kind:ty;)* }) => {
        pub struct $all { $(pub $field: $kind),* }
        impl $all {
            /// All of them, from vulkan-1.dll. None when one is missing.
            pub fn load(vulkan: *mut c_void) -> Option<Self> {
                // SAFETY: The function of that name has that type, in vulkan_core.h.
                Some(Self { $($field: unsafe { std::mem::transmute::<usize, $kind>(address(vulkan, $name)?) }),* })
            }
        }
    };
}

#[cfg(test)]
pub(super) use functions;

functions! { Functions {
    memory_properties c"vkGetPhysicalDeviceMemoryProperties" unsafe extern "system" fn(Handle, *mut MemoryProperties);
    family_properties c"vkGetPhysicalDeviceQueueFamilyProperties" unsafe extern "system" fn(Handle, *mut u32, *mut FamilyProperties);
    device_queue c"vkGetDeviceQueue" unsafe extern "system" fn(Handle, u32, u32, *mut Handle);
    swapchain_images c"vkGetSwapchainImagesKHR" unsafe extern "system" fn(Handle, Handle, *mut u32, *mut Handle) -> i32;
    create_buffer c"vkCreateBuffer" Create<BufferInfo>;
    destroy_buffer c"vkDestroyBuffer" Destroy;
    buffer_needs c"vkGetBufferMemoryRequirements" unsafe extern "system" fn(Handle, Handle, *mut MemoryNeeds);
    allocate c"vkAllocateMemory" Create<AllocateInfo>;
    free c"vkFreeMemory" Destroy;
    bind_buffer c"vkBindBufferMemory" unsafe extern "system" fn(Handle, Handle, Handle, u64) -> i32;
    map c"vkMapMemory" unsafe extern "system" fn(Handle, Handle, u64, u64, u32, *mut *mut c_void) -> i32;
    create_pass c"vkCreateRenderPass" Create<PassInfo>;
    destroy_pass c"vkDestroyRenderPass" Destroy;
    create_set_layout c"vkCreateDescriptorSetLayout" Create<SetLayoutInfo>;
    destroy_set_layout c"vkDestroyDescriptorSetLayout" Destroy;
    create_layout c"vkCreatePipelineLayout" Create<LayoutInfo>;
    destroy_layout c"vkDestroyPipelineLayout" Destroy;
    create_shader c"vkCreateShaderModule" Create<ShaderInfo>;
    destroy_shader c"vkDestroyShaderModule" Destroy;
    create_pipelines c"vkCreateGraphicsPipelines" unsafe extern "system" fn(Handle, Handle, u32, *const PipelineInfo, Ptr, *mut Handle) -> i32;
    destroy_pipeline c"vkDestroyPipeline" Destroy;
    create_view c"vkCreateImageView" Create<ViewInfo>;
    destroy_view c"vkDestroyImageView" Destroy;
    create_framebuffer c"vkCreateFramebuffer" Create<FramebufferInfo>;
    destroy_framebuffer c"vkDestroyFramebuffer" Destroy;
    create_command_pool c"vkCreateCommandPool" Create<CommandPoolInfo>;
    destroy_command_pool c"vkDestroyCommandPool" Destroy;
    allocate_commands c"vkAllocateCommandBuffers" unsafe extern "system" fn(Handle, *const CommandInfo, *mut Handle) -> i32;
    create_set_pool c"vkCreateDescriptorPool" Create<SetPoolInfo>;
    destroy_set_pool c"vkDestroyDescriptorPool" Destroy;
    allocate_sets c"vkAllocateDescriptorSets" unsafe extern "system" fn(Handle, *const SetInfo, *mut Handle) -> i32;
    update_sets c"vkUpdateDescriptorSets" unsafe extern "system" fn(Handle, u32, *const WriteSet, u32, Ptr);
    create_semaphore c"vkCreateSemaphore" Create<PlainInfo>;
    destroy_semaphore c"vkDestroySemaphore" Destroy;
    create_fence c"vkCreateFence" Create<PlainInfo>;
    destroy_fence c"vkDestroyFence" Destroy;
    fence_status c"vkGetFenceStatus" unsafe extern "system" fn(Handle, Handle) -> i32;
    reset_fences c"vkResetFences" unsafe extern "system" fn(Handle, u32, *const Handle) -> i32;
    wait_fences c"vkWaitForFences" unsafe extern "system" fn(Handle, u32, *const Handle, u32, u64) -> i32;
    begin c"vkBeginCommandBuffer" unsafe extern "system" fn(Handle, *const Begin) -> i32;
    end c"vkEndCommandBuffer" unsafe extern "system" fn(Handle) -> i32;
    begin_pass c"vkCmdBeginRenderPass" unsafe extern "system" fn(Handle, *const PassBegin, u32);
    end_pass c"vkCmdEndRenderPass" unsafe extern "system" fn(Handle);
    bind_pipeline c"vkCmdBindPipeline" unsafe extern "system" fn(Handle, u32, Handle);
    bind_sets c"vkCmdBindDescriptorSets" unsafe extern "system" fn(Handle, u32, Handle, u32, u32, *const Handle, u32, Ptr);
    push c"vkCmdPushConstants" unsafe extern "system" fn(Handle, Handle, u32, u32, u32, Ptr);
    set_viewport c"vkCmdSetViewport" unsafe extern "system" fn(Handle, u32, u32, *const Viewport);
    set_scissor c"vkCmdSetScissor" unsafe extern "system" fn(Handle, u32, u32, *const Area);
    draw c"vkCmdDraw" unsafe extern "system" fn(Handle, u32, u32, u32, u32);
    submit c"vkQueueSubmit" unsafe extern "system" fn(Handle, u32, *const Submit, Handle) -> i32;
} }

#[cfg(test)]
mod tests {
    use super::*;
    use std::mem::offset_of;

    /// Sizes given by a C program with vulkan_core.h (header 341).
    #[test]
    fn the_tables_have_the_sizes_of_vulkan_core_h() {
        macro_rules! sizes {
            ($($name:ident $size:literal)*) => { $(assert_eq!(size_of::<$name>(), $size, stringify!($name));)* };
        }
        sizes! {
            SwapchainInfo 104 PresentInfo 64 MemoryProperties 520 FamilyProperties 24 MemoryNeeds 24 BufferInfo 56
            AllocateInfo 32 Attachment 36 Subpass 72 Dependency 28 PassInfo 64 Binding 24 SetLayoutInfo 32 LayoutInfo 48
            ShaderInfo 40 Stage 48 VertexInput 48 Assembly 32 ViewportState 48 Raster 64 Multisample 48
            BlendAttachment 32 Blend 56 Dynamic 32 PipelineInfo 144 ViewInfo 80 FramebufferInfo 64 CommandPoolInfo 24
            CommandInfo 32 SetPoolInfo 40 SetInfo 40 WriteSet 64 PassBegin 64 Begin 32 Submit 72 PlainInfo 24
        }
        assert_eq!([offset_of!(SwapchainInfo, format), offset_of!(SwapchainInfo, extent), offset_of!(SwapchainInfo, layers)], [36, 44, 52]);
        assert_eq!([offset_of!(SwapchainInfo, usage), offset_of!(SwapchainInfo, old)], [56, 96]);
        assert_eq!([offset_of!(PresentInfo, wait_list), offset_of!(PresentInfo, chain_list), offset_of!(PresentInfo, results)], [24, 40, 56]);
        assert_eq!(offset_of!(MemoryProperties, heaps), 260);
    }
}
