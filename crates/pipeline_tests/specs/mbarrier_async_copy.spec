// Broadcast `src[4]` copied asynchronously into shared memory to every thread.
dim M;
dim N;
array src[M];
array out[N];

out[i] = src[4];
