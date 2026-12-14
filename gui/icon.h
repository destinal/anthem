// Anthem's icon, drawn here: a display with a pair of notes on it, white on a blue tile.
// `anthem-gui --icon FILE.png [SIZE]` writes it (packaging/anthem.png is that, at 256).
#pragma once
#include <QtWidgets>

inline QImage anthemIconImage(int size)
{
    QImage img(size, size, QImage::Format_ARGB32_Premultiplied);
    img.fill(Qt::transparent);
    QPainter p(&img);
    p.setRenderHint(QPainter::Antialiasing);
    p.scale(size / 256.0, size / 256.0);
    // the tile
    QLinearGradient blue(0, 14, 0, 242);
    blue.setColorAt(0, QColor(0x3f, 0x82, 0xe4));
    blue.setColorAt(1, QColor(0x1f, 0x4f, 0xa6));
    p.setPen(Qt::NoPen);
    p.setBrush(blue);
    p.drawRoundedRect(QRectF(14, 14, 228, 228), 52, 52);
    // the display, on its foot
    const QColor white(0xff, 0xff, 0xff);
    p.setBrush(Qt::NoBrush);
    p.setPen(QPen(white, 13, Qt::SolidLine, Qt::RoundCap, Qt::RoundJoin));
    p.drawRoundedRect(QRectF(50, 62, 156, 108), 16, 16);
    p.drawLine(QPointF(128, 172), QPointF(128, 194));
    p.drawLine(QPointF(96, 198), QPointF(160, 198));
    // the notes: two heads, their stems, a beam
    p.setPen(Qt::NoPen);
    p.setBrush(white);
    for (const QPointF head : {QPointF(106, 140), QPointF(146, 132)}) {
        p.save();
        p.translate(head);
        p.rotate(-22);
        p.drawEllipse(QPointF(0, 0), 12.5, 9.5);
        p.restore();
    }
    p.setPen(QPen(white, 6, Qt::SolidLine, Qt::FlatCap));
    p.drawLine(QPointF(115.5, 137), QPointF(115.5, 92));
    p.drawLine(QPointF(155.5, 129), QPointF(155.5, 84));
    p.setPen(Qt::NoPen);
    p.drawPolygon(QPolygonF({QPointF(112.5, 88), QPointF(158.5, 80), QPointF(158.5, 93), QPointF(112.5, 101)}));
    return img;
}

inline QIcon anthemIcon()
{
    QIcon icon;
    for (int s : {16, 24, 32, 48, 64, 128, 256})
        icon.addPixmap(QPixmap::fromImage(anthemIconImage(s)));
    return icon;
}
