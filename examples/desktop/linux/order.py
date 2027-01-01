#!/usr/bin/python3
"""What Order.cs is on Windows, as far as tests can tell. Written with Qt 6."""
import sys

from PyQt6.QtGui import QAction
from PyQt6.QtWidgets import (
    QApplication,
    QCheckBox,
    QComboBox,
    QFileDialog,
    QLabel,
    QLineEdit,
    QListWidget,
    QMainWindow,
    QMessageBox,
    QPushButton,
    QTableWidget,
    QTableWidgetItem,
    QSlider,
    QVBoxLayout,
    QWidget,
)
from PyQt6.QtCore import Qt


def marked(widget, name, mark):
    widget.setAccessibleName(name)
    widget.setObjectName(mark)
    return widget


class Order(QMainWindow):
    def __init__(self):
        super().__init__()
        self.setWindowTitle("Order")
        self.resize(420, 560)
        self.status = QLabel("Nothing ordered", objectName="status")
        self.customer = marked(QLineEdit(), "Customer", "customer")
        self.express = QCheckBox("Express")
        self.wood = marked(QComboBox(), "Wood", "wood")
        self.wood.addItems(["Oak", "Pine", "Ash"])
        self.amount = marked(QSlider(Qt.Orientation.Horizontal), "Amount", "amount")
        self.amount.setRange(1, 10)
        order = QPushButton("Order")
        order.clicked.connect(self.order)
        cancel = QPushButton("Cancel")
        cancel.clicked.connect(self.cancel)
        self.parts = marked(QListWidget(), "Parts", "parts")
        self.parts.addItems([f"Part {part}" for part in range(1, 101)])
        prices = marked(QTableWidget(3, 2), "Prices", "prices")
        prices.setHorizontalHeaderLabels(["Wood", "Price"])
        for row, (wood, price) in enumerate((("Oak", "30"), ("Pine", "10"), ("Ash", "20"))):
            prices.setItem(row, 0, QTableWidgetItem(wood))
            prices.setItem(row, 1, QTableWidgetItem(price))
        prices.cellClicked.connect(lambda row, column: self.status.setText(f"Cell {prices.item(row, column).text()}"))

        inside = QWidget()
        lines = QVBoxLayout(inside)
        for part in (self.customer, self.express, self.wood, self.amount, order, cancel, self.status, self.parts, prices):
            lines.addWidget(part)
        self.setCentralWidget(inside)

        menu = self.menuBar().addMenu("&File")
        attach = QAction("&Attach…", self)
        attach.triggered.connect(self.attach)
        reset = QAction("&Reset", self, shortcut="Ctrl+R")
        reset.triggered.connect(lambda: self.status.setText("Reset"))
        menu.addAction(attach)
        menu.addAction(reset)
        menu.addAction("Print").setEnabled(False)

    def order(self):
        express = "Express: " if self.express.isChecked() else ""
        self.status.setText(f"{express}{self.amount.value()} {self.wood.currentText()} for {self.customer.text()}")

    def cancel(self):
        if QMessageBox.question(self, "Cancel", "Really?") == QMessageBox.StandardButton.Yes:
            self.status.setText("Cancelled")

    def attach(self):
        file, _ = QFileDialog.getOpenFileName(self, "Choose a plan")
        self.status.setText(f"Attached {file.rpartition('/')[2]}" if file else "Nothing attached")


app = QApplication(sys.argv)
window = Order()
window.show()
sys.exit(app.exec())
