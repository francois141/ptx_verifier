// Elementwise L1 distance `|a[i] - b[i]|`.
dim N;
array a[N];
array b[N];
array out[N];

out[i] = abs(a[i] - b[i]);
