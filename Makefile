# qbank build
CC ?= cc
VERSION := 1.0.0
BUILD_DIR := build
ifeq ($(USE_SYSTEM_SQLITE),1)
SQLITE_SRC :=
else
SQLITE_SRC := $(wildcard vendor/sqlite3.c)
endif

CFLAGS ?= -O2 -g
CFLAGS += -std=c11 -Wall -Wextra -Wno-unused-parameter -Wno-sign-compare \
          -pthread -Iinclude -Ivendor -Isrc -DQB_VERSION=\"$(VERSION)\"
LDLIBS := -lssl -lcrypto -lpthread -lm

ifneq ($(SQLITE_SRC),)
CFLAGS += -DSQLITE_THREADSAFE=1 -DSQLITE_DEFAULT_WAL_SYNCHRONOUS=1 -DSQLITE_OMIT_LOAD_EXTENSION
OBJS_SQLITE := $(BUILD_DIR)/sqlite3.o
else
LDLIBS += -lsqlite3
OBJS_SQLITE :=
endif

SRCS := $(wildcard src/*.c)
OBJS := $(patsubst src/%.c,$(BUILD_DIR)/%.o,$(SRCS)) $(OBJS_SQLITE)
BIN := $(BUILD_DIR)/qbank

.PHONY: all clean test run musl fmt

all: $(BIN)

$(BUILD_DIR):
	mkdir -p $(BUILD_DIR)

$(BUILD_DIR)/%.o: src/%.c include/qb.h | $(BUILD_DIR)
	$(CC) $(CFLAGS) -MMD -MP -c $< -o $@

$(BUILD_DIR)/sqlite3.o: vendor/sqlite3.c | $(BUILD_DIR)
	$(CC) $(CFLAGS) -w -c $< -o $@

$(BIN): $(OBJS)
	$(CC) $(CFLAGS) $(OBJS) -o $@ $(LDLIBS)

clean:
	rm -rf $(BUILD_DIR)

test: $(BIN)
	./tests/run.sh

run: $(BIN)
	./$(BIN) serve

musl:
	./scripts/build-musl.sh

-include $(OBJS:.o=.d)
