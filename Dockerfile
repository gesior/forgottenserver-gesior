# syntax=docker/dockerfile:1
FROM alpine:3.19.0 AS build
RUN apk add --no-cache \
  build-base \
  boost-dev \
  cmake \
  fmt-dev \
  luajit-dev \
  mariadb-connector-c-dev \
  openssl-dev \
  pugixml-dev \
  samurai

COPY cmake /usr/src/forgottenserver/cmake/
COPY src /usr/src/forgottenserver/src/
COPY CMakeLists.txt CMakePresets.json /usr/src/forgottenserver/
WORKDIR /usr/src/forgottenserver
RUN cmake --preset default && cmake --build --config RelWithDebInfo --preset default

# musl gives each std::thread a 128 KiB stack. Login keeps two NetworkMessage
# buffers (~64 KiB each) live at once, which overflows that stack. This library
# raises the default thread stack to 8 MiB when the caller does not pass attributes.
RUN gcc -shared -fPIC -O2 -o /tmp/libpthread_stack.so -x c - << 'EOF'
#define _GNU_SOURCE
#include <pthread.h>
#include <dlfcn.h>

int pthread_create(pthread_t *thread, const pthread_attr_t *attr,
                   void *(*start_routine)(void *), void *arg)
{
	typedef int (*create_fn)(pthread_t *, const pthread_attr_t *, void *(*)(void *), void *);
	static create_fn real_create = 0;
	if (!real_create) {
		real_create = (create_fn)dlsym(RTLD_NEXT, "pthread_create");
	}
	if (!real_create) {
		return 11;
	}
	if (attr) {
		return real_create(thread, attr, start_routine, arg);
	}

	pthread_attr_t big;
	pthread_attr_init(&big);
	pthread_attr_setstacksize(&big, 8u * 1024u * 1024u);
	int rc = real_create(thread, &big, start_routine, arg);
	pthread_attr_destroy(&big);
	return rc;
}
EOF

FROM alpine:3.19.0
RUN apk add --no-cache \
  boost-iostreams \
  boost-locale \
  boost-system \
  fmt \
  luajit \
  mariadb-connector-c \
  openssl \
  pugixml

COPY --from=build /usr/src/forgottenserver/build/RelWithDebInfo/tfs /bin/tfs
COPY --from=build /tmp/libpthread_stack.so /usr/lib/libpthread_stack.so
ENV LD_PRELOAD=/usr/lib/libpthread_stack.so
COPY data /srv/data/
COPY LICENSE README.md *.dist *.sql key.pem /srv/

EXPOSE 7171 7172
WORKDIR /srv
VOLUME /srv
ENTRYPOINT ["/bin/tfs"]
