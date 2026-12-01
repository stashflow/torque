cmake_minimum_required(VERSION 3.25)
project(torque_native LANGUAGES CXX)

set(CMAKE_CXX_STANDARD 20)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_CXX_EXTENSIONS OFF)

if(MSVC)
  add_compile_options(/W4 /WX /permissive- /utf-8 /EHsc)
else()
  add_compile_options(-Wall -Wextra -Wpedantic -Wconversion -Wsign-conversion -Werror)
endif()

enable_testing()

# Pure, platform-independent bench-rig model (P0). The D3D11/D3D12/Vulkan
# renderers that consume it are P3 work and Windows-only.
add_subdirectory(bench)
