"""Train the evaluation network from `examples/datagen.rs` records.

    python tools/nnue/train.py src/engine/net.nnue DATA_DIR [EPOCHS]

The layout and quantisation must match src/engine/nnue.rs.
"""
import glob
import sys
import time

import numpy as np
import torch

HIDDEN, BUCKETS, QA, QB, SCALE = 256, 8, 255, 64, 400
RECORD = 32
BATCH = 16384
RESULT_WEIGHT = 0.35


def load(directory):
    parts = []
    for path in sorted(glob.glob(f"{directory}/*.bin")):
        raw = np.fromfile(path, dtype=np.uint8)
        parts.append(raw[: len(raw) // RECORD * RECORD].reshape(-1, RECORD))
    return np.concatenate(parts)


def decode(records):
    """Records (B, 32) on the GPU -> features of both views, bucket, targets."""
    dev = records.device
    r = records.long()
    b = r.shape[0]
    shifts = torch.arange(8, device=dev)
    occ = ((r[:, :8, None] >> shifts) & 1).reshape(b, 64)
    nibbles = torch.stack((r[:, 8:24] & 15, r[:, 8:24] >> 4), dim=2).reshape(b, 32)
    rank = (occ.cumsum(1) - 1).clamp(0, 31)
    piece = nibbles.gather(1, rank)  # only meaningful where occ == 1
    color, kind = piece // 6, piece % 6
    sq = torch.arange(64, device=dev).expand(b, 64)

    views = []
    for view in range(2):
        s = sq ^ (56 * view)
        king = ((occ == 1) & (kind == 5) & (color == view)).float().argmax(1)
        mirror = (king % 8 >= 4).long()[:, None] * 7
        index = (color ^ view) * 384 + kind * 64 + (s ^ mirror)
        x = torch.zeros(b, 768, device=dev)
        x.scatter_add_(1, index, occ.float())
        views.append(x)

    stm = r[:, 27]
    own = torch.where(stm[:, None] == 0, views[0], views[1])
    other = torch.where(stm[:, None] == 0, views[1], views[0])
    bucket = ((occ.sum(1) - 2) // 4).clamp(0, BUCKETS - 1)

    score = r[:, 24] | (r[:, 25] << 8)
    score = torch.where(score >= 32768, score - 65536, score).float()
    result = r[:, 26].float() / 2
    sign = 1 - 2 * stm.float()
    score = score * sign
    result = torch.where(stm == 0, result, 1 - result)
    target = RESULT_WEIGHT * result + (1 - RESULT_WEIGHT) * torch.sigmoid(score / SCALE)
    return own, other, bucket, target


class Net(torch.nn.Module):
    def __init__(self):
        super().__init__()
        self.features = torch.nn.Linear(768, HIDDEN)
        self.output = torch.nn.Linear(2 * HIDDEN, BUCKETS)
        with torch.no_grad():
            self.features.weight.uniform_(-0.1, 0.1)
            self.features.bias.zero_()
            self.output.weight.uniform_(-0.05, 0.05)
            self.output.bias.zero_()

    def forward(self, own, other, bucket):
        hidden = torch.cat((self.features(own), self.features(other)), 1).clamp(0, 1).square()
        return self.output(hidden).gather(1, bucket[:, None])[:, 0]

    def clip(self):
        with torch.no_grad():
            self.features.weight.clamp_(-1.98, 1.98)
            self.output.weight.clamp_(-1.98, 1.98)


def export(net, path):
    def q(t, scale):
        return (t.detach().cpu().numpy() * scale).round().clip(-32768, 32767).astype("<i2")

    with open(path, "wb") as f:
        f.write(q(net.features.weight.T, QA).tobytes())  # input by hidden
        f.write(q(net.features.bias, QA).tobytes())
        f.write(q(net.output.weight, QB).tobytes())  # bucket by (own, other)
        f.write(q(net.output.bias, QA * QB).tobytes())


def main():
    out, directory = sys.argv[1], sys.argv[2]
    epochs = int(sys.argv[3]) if len(sys.argv) > 3 else 20
    torch.manual_seed(1)
    data = torch.from_numpy(load(directory))
    dev = "cuda" if torch.cuda.is_available() else "cpu"
    # Hold out the last 1% to watch for overfitting.
    split = len(data) * 99 // 100
    train, valid = data[:split], data[split:].to(dev)
    print(f"{len(data)} positions on {dev}", flush=True)
    if len(train) * RECORD < 1.6e9:
        train = train.to(dev)

    net = Net().to(dev)
    optimiser = torch.optim.AdamW(net.parameters(), lr=1e-3, weight_decay=0.01, fused=dev == "cuda")
    schedule = torch.optim.lr_scheduler.CosineAnnealingLR(optimiser, epochs, eta_min=2e-5)

    def loss_of(batch):
        own, other, bucket, target = decode(batch)
        return (torch.sigmoid(net(own, other, bucket)) - target).abs().pow(2.5).mean()

    for epoch in range(epochs):
        start = time.time()
        order = torch.randperm(len(train), device=train.device)
        total, count = 0.0, 0
        for i in range(0, len(train) - BATCH + 1, BATCH):
            batch = train[order[i : i + BATCH]].to(dev, non_blocking=True)
            optimiser.zero_grad(set_to_none=True)
            loss = loss_of(batch)
            loss.backward()
            optimiser.step()
            net.clip()
            total += loss.detach()
            count += 1
        schedule.step()
        with torch.no_grad():
            chunks = [loss_of(valid[i : i + BATCH]) for i in range(0, len(valid), BATCH)]
        print(
            f"epoch {epoch + 1}/{epochs} train {total / count:.5f} "
            f"valid {sum(chunks) / len(chunks):.5f} {time.time() - start:.0f}s",
            flush=True,
        )
        export(net, out)


if __name__ == "__main__":
    main()
