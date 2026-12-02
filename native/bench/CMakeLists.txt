add_library(torque_bench_model STATIC src/scene_spec.cpp src/cpu_work.cpp)
target_include_directories(torque_bench_model PUBLIC include)

add_executable(torque_bench_model_tests tests/scene_spec_tests.cpp)
target_link_libraries(torque_bench_model_tests PRIVATE torque_bench_model)
add_test(NAME torque_bench_model_tests COMMAND torque_bench_model_tests)

# D3D11 backend: Windows only (status WRITTEN until built in LAB-BUILD-1).
if(WIN32)
  add_executable(torque_bench_d3d11 d3d11/bench_d3d11.cpp)
  target_link_libraries(torque_bench_d3d11 PRIVATE torque_bench_model d3d11 dxgi d3dcompiler)
  target_compile_definitions(torque_bench_d3d11 PRIVATE UNICODE _UNICODE NOMINMAX WIN32_LEAN_AND_MEAN)
  if(MSVC)
    target_link_options(torque_bench_d3d11 PRIVATE /SUBSYSTEM:CONSOLE)
  endif()
endif()
