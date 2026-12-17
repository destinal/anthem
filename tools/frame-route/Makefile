# SPDX-License-Identifier: MIT
CFLAGS ?= -O2
CXXFLAGS ?= -O3
CPPFLAGS += -Ibuild $(shell pkg-config --cflags vulkan)
LDLIBS += $(shell pkg-config --libs vulkan) -lm
GLSLC ?= glslc
SHADERS = build/quad_vert.inc build/tex_frag.inc build/dst_frag.inc

all: build/libframe_route.a build/lin
demo: build/shared-memory-demo
check: build/lin
	build/lin correct
	FMT=16 build/lin correct

build:
	mkdir -p $@
build/%_frag.inc: %.frag | build
	$(GLSLC) --target-env=vulkan1.3 -mfmt=num $< -o $@
build/%_vert.inc: %.vert | build
	$(GLSLC) --target-env=vulkan1.3 -mfmt=num $< -o $@
build/frame_route.o: frame_route.c frame_route.h build/probe_vert.inc build/probe_frag.inc
	$(CC) $(CPPFLAGS) $(CFLAGS) -std=c11 -c $< -o $@
build/libframe_route.a: build/frame_route.o
	$(AR) rcs $@ $<
build/lin: lin.c renderer.h frame_route.h $(SHADERS) build/libframe_route.a
	$(CC) $(CPPFLAGS) $(CFLAGS) -std=c11 $< build/libframe_route.a $(LDLIBS) -o $@
build/core.o: demo/core.c renderer.h frame_route.h $(SHADERS) build/panel_frag.inc build/blur_frag.inc build/glass_frag.inc
	$(CC) $(CPPFLAGS) $(CFLAGS) -std=c11 -c $< -o $@
build/shared-memory-demo: demo/main.cpp build/core.o build/libframe_route.a
	$(CXX) $(CPPFLAGS) $(CXXFLAGS) -std=c++20 -fPIC $(shell pkg-config --cflags Qt6Widgets) $^ $(shell pkg-config --libs Qt6Widgets) $(LDLIBS) -o $@
clean:
	rm -rf build
.PHONY: all demo check clean
vpath %.frag demo
